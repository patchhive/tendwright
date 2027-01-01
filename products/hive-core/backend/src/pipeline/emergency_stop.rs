//! The emergency stop: place it, pass it on, and say what it did and did not stop.
//!
//! A product counts as stopped only once it has confirmed the order. HiveCore keeps asking one
//! that did not, and the same goes for the end of a stop.

use std::time::Duration;

use axum::{extract::State, http::StatusCode, Json};
use chrono::{DateTime, Utc};
use futures_util::future::join_all;
use patchhive_product_core::{
    activity,
    emergency_stop::{self, OperationState, StopAnswer, StopOrder, StoppedOperation},
    hivecore_kernel::DeploymentTopology,
    hivecore_policy::{PrReservationExpiration, PrReservationState},
};
use serde::{Deserialize, Serialize};

use super::types::{
    api_error, authorized_request, resolve_api_url, HiveApiError, ProductStoredAuth,
};
use crate::{
    db,
    models::{ok, ApiEnvelope},
    state::{product_catalog, AppState, ProductDefinition},
};

const ASK_EVERY: Duration = Duration::from_secs(5);
/// A product that is gone for good must not be asked that often about the end of a stop.
const ASK_ABOUT_THE_END_EVERY_SECONDS: i64 = 60;

/// The endpoint and the loop must not pass on two orders at once.
static ASKING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Debug, Serialize)]
pub struct EmergencyStopStatus {
    pub on: bool,
    /// The newest stop, also once it is over. Null if there never was one.
    pub stop: Option<Stop>,
    /// Every product that can write to GitHub.
    pub products: Vec<ProductStop>,
    /// What runs in the other products. They only read, so the stop leaves them alone.
    pub reading: Vec<StoppedOperation>,
    /// False when they run elsewhere, where HiveCore does not see their jobs.
    pub reading_is_known: bool,
    pub publications: Vec<Publication>,
}

#[derive(Debug, Serialize)]
pub struct Stop {
    pub id: String,
    pub reason: String,
    pub engaged_at: String,
    pub ended_at: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ProductStop {
    pub product: String,
    /// It has the newest order, and obeys it.
    pub confirmed: bool,
    /// Why it did not answer the last time. Empty when it did, or was not asked yet.
    pub problem: String,
    pub answered_at: Option<String>,
    /// What it was doing, as of `answered_at`. Null when it did not say, which is not nothing.
    pub operations: Option<Vec<StoppedOperation>>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PublicationOutcome {
    /// No pull request came of it.
    NotPublished,
    Published,
    /// It had begun, and nobody has said yet how it ended.
    Unconfirmed,
    Unknown,
}

/// A pull request slot that was taken when the stop began.
#[derive(Debug, Serialize)]
pub struct Publication {
    pub product: String,
    pub repository: String,
    pub run_id: String,
    /// It had begun before the stop. Otherwise the stop came first.
    pub started: bool,
    pub outcome: PublicationOutcome,
    pub pr_url: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct EngageRequest {
    #[serde(default)]
    pub reason: String,
}

#[derive(Debug, Deserialize)]
pub struct EndRequest {
    /// The stop that the page shows, so that an old page cannot end a newer one.
    pub id: String,
}

type ApiResult = Result<Json<ApiEnvelope<EmergencyStopStatus>>, HiveApiError>;

fn unavailable(error: impl std::fmt::Display) -> HiveApiError {
    tracing::error!(%error, "could not read or save the emergency stop");
    api_error(
        StatusCode::SERVICE_UNAVAILABLE,
        "emergency_stop_unavailable",
        format!("HiveCore could not read or save the emergency stop: {error}"),
    )
}

pub async fn emergency_stop_status() -> ApiResult {
    Ok(Json(ok(status().map_err(unavailable)?)))
}

pub async fn engage_emergency_stop(
    State(state): State<AppState>,
    Json(request): Json<EngageRequest>,
) -> ApiResult {
    let reason = match request.reason.trim() {
        "" => "No reason was given.",
        reason if reason.len() > 1_000 => {
            return Err(api_error(
                StatusCode::BAD_REQUEST,
                "invalid_stop_reason",
                "The reason can have at most 1000 characters.",
            ))
        }
        reason => reason,
    };
    let order = db::engage_emergency_stop(reason).map_err(unavailable)?;
    tracing::warn!(id = order.id, reason, "the emergency stop is on");
    pass_on(&state, order).await
}

pub async fn end_emergency_stop(
    State(state): State<AppState>,
    Json(request): Json<EndRequest>,
) -> ApiResult {
    let order = db::end_emergency_stop(&request.id)
        .map_err(unavailable)?
        .ok_or_else(|| {
            api_error(
                StatusCode::CONFLICT,
                "emergency_stop_not_on",
                "This emergency stop is not on anymore. Read the page again.",
            )
        })?;
    tracing::warn!(id = order.id, "the emergency stop was ended");
    pass_on(&state, order).await
}

async fn pass_on(state: &AppState, order: StopOrder) -> ApiResult {
    // At once for everything that runs in this process. The products are asked in any case.
    emergency_stop::apply(&order);
    ask_products(state, |_| true).await.map_err(unavailable)?;
    emergency_stop_status().await
}

/// The products that can write to GitHub, by their own manifests.
fn writers() -> impl Iterator<Item = &'static ProductDefinition> {
    product_catalog()
        .iter()
        .filter(|product| product.safety.writes_external_state && crate::serves(&product.slug))
}

async fn ask_products(
    state: &AppState,
    wanted: impl Fn(&ProductDefinition) -> bool,
) -> rusqlite::Result<()> {
    let _asking = ASKING.lock().await;
    let Some(order) = db::emergency_stop_order()? else {
        return Ok(());
    };
    let asked = writers().filter(|product| wanted(product));
    let answers = join_all(asked.map(|product| {
        let order = &order;
        async move { (product, ask(state, product, order).await) }
    }))
    .await;
    for (product, answer) in answers {
        if let Err(problem) = &answer {
            tracing::warn!(
                product = product.slug,
                problem,
                "did not confirm the emergency stop order"
            );
        }
        db::record_emergency_stop_delivery(&product.slug, &answer)?;
    }
    Ok(())
}

async fn ask(
    state: &AppState,
    product: &ProductDefinition,
    order: &StopOrder,
) -> Result<StopAnswer, String> {
    let overrides = db::read_product_overrides()
        .map_err(|error| format!("HiveCore could not read its settings: {error}"))?;
    let settings = overrides.get(&product.slug);
    let url = resolve_api_url(settings.map(|item| item.api_url.as_str()), product);
    let auth = ProductStoredAuth::for_product(product, settings);
    if url.trim().is_empty() || !auth.machine_auth_configured() {
        return Err("HiveCore has no address or service token for it.".into());
    }
    let url = format!("{}{}", url.trim_end_matches('/'), emergency_stop::PATH);
    let answer = authorized_request(state.client.post(url).json(order), &auth)
        .send()
        .await
        .map_err(|error| {
            if error.is_connect() {
                "HiveCore could not connect to it.".to_string()
            } else {
                format!("It did not answer: {error}")
            }
        })?;
    let status = answer.status();
    if !status.is_success() {
        return Err(format!(
            "It answered with HTTP {status}. A version from before the emergency stop does that too."
        ));
    }
    answer
        .json()
        .await
        .map_err(|error| format!("Its answer could not be read: {error}"))
}

/// Whether it is time to ask this product again.
fn is_due(order: &StopOrder, delivery: Option<&db::StopDelivery>, now: DateTime<Utc>) -> bool {
    let Some(delivery) = delivery else {
        return true;
    };
    if order.is_on() {
        return true;
    }
    let asked = DateTime::parse_from_rfc3339(&delivery.asked_at)
        .map_or(DateTime::UNIX_EPOCH, |time| time.to_utc());
    delivery.revision != order.revision
        && (now - asked).num_seconds() >= ASK_ABOUT_THE_END_EVERY_SECONDS
}

async fn look(state: &AppState) -> rusqlite::Result<()> {
    let Some(order) = db::emergency_stop_order()? else {
        return Ok(());
    };
    let mut due = Vec::new();
    for product in writers() {
        let delivery = db::emergency_stop_delivery(&product.slug)?;
        if is_due(&order, delivery.as_ref(), Utc::now()) {
            due.push(product.slug.as_str());
        }
    }
    if due.is_empty() {
        return Ok(());
    }
    ask_products(state, |product| due.contains(&product.slug.as_str())).await
}

pub(crate) fn start_background_loop() {
    tokio::spawn(async {
        let state = AppState::new();
        loop {
            tokio::time::sleep(ASK_EVERY).await;
            if let Err(error) = look(&state).await {
                tracing::error!(%error, "could not follow the emergency stop");
            }
        }
    });
}

fn status() -> rusqlite::Result<EmergencyStopStatus> {
    let order = db::emergency_stop_order()?;
    let record = match &order {
        Some(order) => db::emergency_stop_record(&order.id)?,
        None => None,
    };
    let on = order.as_ref().is_some_and(StopOrder::is_on);
    let mut products = Vec::new();
    if let Some(order) = &order {
        for product in writers() {
            let delivery = db::emergency_stop_delivery(&product.slug)?;
            products.push(product_stop(&product.slug, order, delivery));
        }
    }
    let mut publications = Vec::new();
    for found in record.iter().flat_map(|record| &record.publications) {
        if let Some(slot) = db::pr_budget_reservation(&found.reservation_id)? {
            let (outcome, pr_url) = outcome(&slot.lifecycle);
            publications.push(Publication {
                product: slot.product,
                repository: slot.repository,
                run_id: slot.run_id,
                started: found.started,
                outcome,
                pr_url,
            });
        }
    }
    let reading_is_known = crate::runtime_topology() == DeploymentTopology::UnifiedInProcess;
    let reading = if on && reading_is_known {
        reading()
    } else {
        Vec::new()
    };
    Ok(EmergencyStopStatus {
        on,
        // Without its record, the order still says all of this.
        stop: order.map(|order| Stop {
            ended_at: record.and_then(|record| record.ended_at),
            id: order.id,
            reason: order.reason,
            engaged_at: order.engaged_at,
        }),
        products,
        reading,
        reading_is_known,
        publications,
    })
}

fn reading() -> Vec<StoppedOperation> {
    let writes = |slug: &str| writers().any(|product| product.slug == slug);
    activity::current()
        .into_iter()
        .filter(|job| !writes(job.product))
        .map(|job| StoppedOperation {
            run_id: None,
            kind: job.product.into(),
            repository: job.repository,
            started_at: Some(job.started_at),
            state: OperationState::CannotCancel,
        })
        .collect()
}

fn product_stop(slug: &str, order: &StopOrder, delivery: Option<db::StopDelivery>) -> ProductStop {
    let Some(delivery) = delivery else {
        return ProductStop {
            product: slug.into(),
            confirmed: false,
            problem: String::new(),
            answered_at: None,
            operations: None,
        };
    };
    // What it said about an earlier order says nothing about this one.
    let confirmed = delivery.revision == order.revision;
    let answer = delivery.answer.filter(|_| confirmed);
    ProductStop {
        product: slug.into(),
        confirmed,
        problem: delivery.problem,
        answered_at: delivery.answered_at.filter(|_| confirmed),
        operations: answer.map(|answer| answer.operations),
    }
}

fn outcome(slot: &PrReservationState) -> (PublicationOutcome, Option<String>) {
    use PublicationOutcome::{NotPublished, Published, Unconfirmed, Unknown};
    match slot {
        PrReservationState::Reserved { .. } => (NotPublished, None),
        PrReservationState::Publishing { .. } => (Unconfirmed, None),
        PrReservationState::Committed { pr_url, .. } => (Published, Some(pr_url.clone())),
        // A slot with an address is freed when its pull request is closed.
        PrReservationState::Released { pr_url, .. } => match pr_url {
            Some(url) => (Published, Some(url.clone())),
            None => (NotPublished, None),
        },
        PrReservationState::Expired {
            pr_url, expiration, ..
        } => match expiration {
            PrReservationExpiration::BeforePullRequest => (NotPublished, None),
            PrReservationExpiration::PublishingLease => (Unconfirmed, pr_url.clone()),
            PrReservationExpiration::CommittedLease => (Published, pr_url.clone()),
        },
        PrReservationState::Unknown { pr_url, .. } => (Unknown, pr_url.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use emergency_stop::StopState;

    fn order(state: StopState, revision: i64) -> StopOrder {
        StopOrder {
            id: "stop_1".into(),
            state,
            reason: "x".into(),
            engaged_at: "2027-01-01T00:00:00Z".into(),
            revision,
        }
    }

    fn delivery(revision: i64, asked_at: &str) -> db::StopDelivery {
        db::StopDelivery {
            revision,
            answer: Some(StopAnswer {
                order: order(StopState::On, revision),
                operations: Vec::new(),
            }),
            answered_at: Some(asked_at.into()),
            problem: String::new(),
            asked_at: asked_at.into(),
        }
    }

    #[test]
    fn silence_is_unknown_and_never_nothing() {
        let on = order(StopState::On, 2);
        let never = product_stop("repo-reaper", &on, None);
        assert!(!never.confirmed && never.operations.is_none());
        // It knew an earlier order only.
        let late = product_stop("repo-reaper", &on, Some(delivery(1, "x")));
        assert!(!late.confirmed && late.operations.is_none() && late.answered_at.is_none());
        let confirmed = product_stop("repo-reaper", &on, Some(delivery(2, "x")));
        assert!(confirmed.confirmed && confirmed.operations == Some(Vec::new()));
    }

    #[test]
    fn a_product_that_is_gone_is_asked_less_often_about_the_end() {
        let asked = "2027-01-01T00:00:00Z";
        let after = |seconds| {
            DateTime::parse_from_rfc3339(asked).unwrap().to_utc()
                + chrono::Duration::seconds(seconds)
        };
        let (on, off) = (order(StopState::On, 2), order(StopState::Off, 3));
        assert!(is_due(&off, None, after(0)));
        assert!(is_due(&on, Some(&delivery(2, asked)), after(5)));
        assert!(!is_due(&off, Some(&delivery(2, asked)), after(5)));
        assert!(is_due(&off, Some(&delivery(2, asked)), after(60)));
        assert!(!is_due(&off, Some(&delivery(3, asked)), after(9_999)));
    }

    #[test]
    fn a_publication_that_began_is_never_called_stopped_without_evidence() {
        let expires_at = String::new;
        let publishing = PrReservationState::Publishing {
            expires_at: expires_at(),
        };
        assert_eq!(outcome(&publishing).0, PublicationOutcome::Unconfirmed);
        let released = |pr_url: Option<&str>| PrReservationState::Released {
            pr_url: pr_url.map(str::to_owned),
            reason: "x".into(),
        };
        assert_eq!(outcome(&released(None)).0, PublicationOutcome::NotPublished);
        assert_eq!(
            outcome(&released(Some("u"))).0,
            PublicationOutcome::Published
        );
    }
}
