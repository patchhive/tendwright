//! One search over the suite's records: HiveCore's own tables, and the runs that each
//! specialist lists.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use futures_util::future::join_all;
use patchhive_product_core::contract::{ProductRunSummary, RunLifecycleStatus};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
    fetch_product_runs, home::repository_of, resolve_api_url, types::api_error, ProductStoredAuth,
};
use crate::{
    db::{self, Found, FoundKind, FoundRecords, SHOWN},
    models::{ok, ApiEnvelope, ProductOverride},
    state::{product_catalog, AppState, ProductDefinition},
};

const LONGEST: usize = 200;
const MOST_WORDS: usize = 8;

#[derive(Debug, Deserialize)]
pub struct SearchQuery {
    #[serde(default)]
    q: String,
}

#[derive(Debug, Serialize)]
pub struct SearchResponse {
    #[serde(flatten)]
    records: FoundRecords,
    runs: FoundKind,
    /// Specialists whose newest run failed. The next success closes the incident.
    incidents: FoundKind,
    /// Specialists whose runs could not be searched, and why.
    silent: Vec<Silent>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Silent {
    product: String,
    problem: String,
}

pub async fn search(
    State(state): State<AppState>,
    Query(query): Query<SearchQuery>,
) -> Result<Json<ApiEnvelope<SearchResponse>>, (StatusCode, Json<ApiEnvelope<Value>>)> {
    let words = words(&query.q).ok_or_else(|| {
        api_error(
            StatusCode::BAD_REQUEST,
            "invalid_search",
            format!("Search for 2 to {LONGEST} characters and at most {MOST_WORDS} words."),
        )
    })?;
    let records = db::search_records(&words).map_err(|error| {
        tracing::error!(%error, "could not search the saved records");
        api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "search_unavailable",
            "HiveCore could not search its records.",
        )
    })?;

    let overrides = db::product_overrides();
    let asked: Vec<_> = product_catalog()
        .iter()
        .map(|product| (product, overrides.get(&product.slug)))
        .filter(|(product, saved)| {
            product.slug != "hive-core" && saved.is_none_or(|saved| saved.enabled)
        })
        .collect();
    let answers = join_all(asked.iter().map(|(product, saved)| async {
        let answer = listed_runs(&state, product, *saved).await;
        (product.slug.as_str(), product.title.as_str(), answer)
    }))
    .await;

    let mut runs = Vec::new();
    let mut incidents = Vec::new();
    let mut silent = Vec::new();
    for (slug, title, answer) in answers {
        match answer {
            Ok(listed) => {
                incidents.extend(open_incident(slug, title, &listed, &words));
                let matching = listed.iter().filter(|run| holds(run, slug, title, &words));
                runs.extend(matching.map(|run| found_run(slug, run)));
            }
            Err(problem) => silent.push(Silent {
                product: slug.into(),
                problem,
            }),
        }
    }
    // A specialist lists only its newest runs, but it can open any saved one by its id.
    if let (true, Some(id)) = (runs.is_empty(), run_id(&words, &query.q)) {
        let asked = asked
            .iter()
            .map(|(product, _)| older_run(&state, product, id));
        runs.extend(join_all(asked).await.into_iter().flatten());
    }
    Ok(Json(ok(SearchResponse {
        records,
        runs: newest(runs),
        incidents: newest(incidents),
        silent,
    })))
}

/// The words of a search, or nothing when it is too short or too long. People write `#12`
/// for number 12.
fn words(query: &str) -> Option<Vec<String>> {
    let words: Vec<String> = query
        .split_whitespace()
        .map(|word| word.trim_start_matches('#').to_lowercase())
        .filter(|word| !word.is_empty())
        .collect();
    let length = query.trim().chars().count();
    ((2..=LONGEST).contains(&length) && (1..=MOST_WORDS).contains(&words.len())).then_some(words)
}

/// One long word with a digit and no spaces can be the id of a run. The shortest ids have 12
/// characters. The specialist compares it exactly,
/// so the letters stay as they were typed.
fn run_id<'a>(words: &[String], query: &'a str) -> Option<&'a str> {
    let id = query.trim();
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    let digit = id.contains(|c: char| c.is_ascii_digit());
    (words.len() == 1 && digit && (12..=64).contains(&id.len()) && id.chars().all(plain))
        .then_some(id)
}

async fn listed_runs(
    state: &AppState,
    product: &ProductDefinition,
    saved: Option<&ProductOverride>,
) -> Result<Vec<ProductRunSummary>, String> {
    let url = resolve_api_url(saved.map(|saved| saved.api_url.as_str()), product);
    if url.trim().is_empty() {
        return Err("No address is configured.".into());
    }
    let auth = ProductStoredAuth::for_product(product, saved);
    let answer = fetch_product_runs(&state.client, &url, &auth).await?;
    Ok(answer.runs)
}

async fn older_run(state: &AppState, product: &ProductDefinition, id: &str) -> Option<Found> {
    let path = Path((product.slug.clone(), id.to_owned()));
    let answer = super::overview::product_run_detail(State(state.clone()), path).await;
    let run = answer.ok()?.0.data?;
    run.detail_ok.then(|| Found {
        id: id.to_owned(),
        title: format!("Run {id}"),
        state: String::new(),
        product: Some(product.slug.clone()),
        work_items: None,
        at: String::new(),
    })
}

fn holds(run: &ProductRunSummary, slug: &str, title: &str, words: &[String]) -> bool {
    let repository = repository_of(run).unwrap_or_default();
    let fields = [
        &run.id,
        &run.title,
        &run.summary,
        &run.status,
        &repository,
        slug,
        title,
    ];
    let text = fields.join(" ").to_lowercase();
    words.iter().all(|word| text.contains(word.as_str()))
}

fn found_run(slug: &str, run: &ProductRunSummary) -> Found {
    let lifecycle = serde_json::to_value(&run.lifecycle_status).ok();
    Found {
        id: run.id.clone(),
        title: match (run.title.is_empty(), repository_of(run)) {
            (true, _) => format!("Run {}", run.id),
            (false, Some(name)) if !run.title.contains(&name) => format!("{}, {name}", run.title),
            (false, _) => run.title.clone(),
        },
        state: lifecycle
            .and_then(|state| state.as_str().map(str::to_owned))
            .unwrap_or_default(),
        product: Some(slug.to_owned()),
        work_items: None,
        at: run.created_at.clone(),
    }
}

/// An incident as the Incidents page has it: failed runs since the last success. Runs that
/// have not ended prove nothing.
fn open_incident(
    slug: &str,
    title: &str,
    listed: &[ProductRunSummary],
    words: &[String],
) -> Option<Found> {
    let mut ended: Vec<_> = listed
        .iter()
        .filter(|run| {
            matches!(
                run.lifecycle_status,
                RunLifecycleStatus::Completed | RunLifecycleStatus::Failed
            )
        })
        .filter_map(|run| Some((time(&run.created_at)?, run)))
        .collect();
    ended.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    let failed: Vec<_> = ended
        .iter()
        .take_while(|(_, run)| run.lifecycle_status == RunLifecycleStatus::Failed)
        .map(|(_, run)| run)
        .collect();
    let (first, count) = (failed.last()?, failed.len());
    let named = words.iter().all(|word| {
        format!("{slug} {title} incident failed")
            .to_lowercase()
            .contains(word)
    });
    (named || failed.iter().any(|run| holds(run, slug, title, words))).then(|| Found {
        id: slug.to_owned(),
        title: match count {
            1 => format!("{title} failed on its last run"),
            _ => format!("{title} failed {count} times in a row"),
        },
        state: "open".into(),
        product: Some(slug.to_owned()),
        work_items: None,
        at: first.created_at.clone(),
    })
}

fn time(at: &str) -> Option<i64> {
    let at = chrono::DateTime::parse_from_rfc3339(at).ok()?;
    Some(at.timestamp_millis())
}

fn newest(mut items: Vec<Found>) -> FoundKind {
    items.sort_by_key(|item| std::cmp::Reverse(time(&item.at)));
    let total = items.len() as u64;
    items.truncate(SHOWN);
    FoundKind { items, total }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(id: &str, hour: u32, lifecycle_status: RunLifecycleStatus) -> ProductRunSummary {
        ProductRunSummary {
            id: id.into(),
            lifecycle_status,
            status: String::new(),
            title: "Nightly scan".into(),
            summary: String::new(),
            created_at: format!("2027-01-01T{hour:02}:00:00Z"),
            updated_at: String::new(),
            detail_path: String::new(),
            raw: serde_json::json!({ "repo": "Acme/calc" }),
        }
    }

    fn of(text: &str) -> Vec<String> {
        words(text).unwrap()
    }

    #[test]
    fn a_search_needs_two_characters_and_few_words() {
        assert_eq!(of("  Acme/Calc #12 "), ["acme/calc", "12"]);
        for refused in ["", " a ", "##", "a b c d e f g h i", &"x".repeat(201)] {
            assert_eq!(words(refused), None, "{refused}");
        }
    }

    #[test]
    fn only_one_plain_long_word_is_asked_about_as_a_run_id() {
        for id in ["3DC05b1f-5b02-4dcd", "d16fe6af-682"] {
            assert_eq!(run_id(&of(id), id), Some(id));
        }
        for other in [
            "acme/calc-and-7more",
            "repository-pressure",
            "3dc05b1f",
            "3dc05b1f-5b02-4dcd two",
        ] {
            assert_eq!(run_id(&of(other), other), None);
        }
    }

    #[test]
    fn a_run_is_found_by_its_repository_and_its_specialist() {
        let run = run("r1", 1, RunLifecycleStatus::Held);
        let found = |text| holds(&run, "signal-hive", "SignalHive", &of(text));
        assert!(found("acme nightly") && found("signalhive r1"));
        assert!(!found("acme weekly"));
        let shown = found_run("signal-hive", &run);
        assert_eq!(shown.title, "Nightly scan, Acme/calc");
        assert_eq!(shown.state, "held");
    }

    #[test]
    fn an_incident_lasts_until_the_next_success() {
        use RunLifecycleStatus::{Completed, Failed, Running};
        let incident = |runs: &[ProductRunSummary], text| {
            open_incident("signal-hive", "SignalHive", runs, &of(text))
        };
        let failing = [
            run("a", 1, Completed),
            run("b", 2, Failed),
            run("d", 4, Running),
            run("c", 3, Failed),
        ];
        let open = incident(&failing, "acme").unwrap();
        assert_eq!(open.title, "SignalHive failed 2 times in a row");
        assert_eq!(open.at, "2027-01-01T02:00:00Z");
        assert!(incident(&failing, "incident").is_some());
        assert!(incident(&failing, "repo-reaper").is_none());
        let over = [run("b", 2, Failed), run("c", 3, Completed)];
        assert!(incident(&over, "acme").is_none());
    }

    #[test]
    fn what_is_not_shown_is_counted() {
        let runs = (0..9).map(|hour| run("r", hour, RunLifecycleStatus::Completed));
        let found = newest(runs.map(|run| found_run("signal-hive", &run)).collect());
        assert_eq!((found.items.len(), found.total), (SHOWN, 9));
        assert_eq!(found.items[0].at, "2027-01-01T08:00:00Z");
    }
}
