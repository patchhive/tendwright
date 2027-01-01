//! What became of an action, according to the product that ran it. "It answered 200" says only
//! that the product was there.

use serde_json::Value;

use crate::{conductor::WorkLifecycle, models::ProductActionEvent};

/// The product did it, or looked and found nothing to do.
pub const DISPATCHED: &str = "dispatched";
/// The product decided not to do it: busy, not set up, or a rule was in the way.
pub const REFUSED: &str = "refused";
/// The product tried and did not manage.
pub const FAILED: &str = "failed";
/// Nobody knows. The product may have done it.
pub const UNCERTAIN: &str = "uncertain";

/// The names under which a product's answer gives the id of a run.
const RUN_IDS: &[&str] = &["run_id", "scan_id", "job_id"];

/// What work is charged when the product does not say what it cost.
pub const ESTIMATED_AI_CENTS: u64 = 100;

#[derive(Debug, PartialEq, Eq)]
pub struct Verdict {
    pub status: &'static str,
    /// Why, unless it was done.
    pub reason: String,
}

impl Verdict {
    fn new(status: &'static str, reason: impl Into<String>) -> Self {
        let reason = reason.into();
        Self { status, reason }
    }
}

/// Every event of a stream, as its name and data.
fn events(raw: &str) -> impl Iterator<Item = (&str, Value)> {
    raw.split("\n\n").filter_map(|block| {
        let field = |name| block.lines().find_map(|line| line.strip_prefix(name));
        let data = serde_json::from_str(field("data:")?.trim()).ok()?;
        Some((field("event:")?.trim(), data))
    })
}

fn final_event(raw: &str) -> Option<(&str, Value)> {
    events(raw).filter(|(name, _)| *name == "done").last()
}

/// The answer itself. For a stream, its final event.
pub fn answer(response: &Value) -> Value {
    let raw = response.get("raw").and_then(Value::as_str);
    raw.and_then(final_event)
        .map_or_else(|| response.clone(), |(_, data)| data)
}

/// Whether a product can say later how an action ended.
pub fn can_be_asked(product_slug: &str) -> bool {
    product_slug == "repo-reaper"
}

/// Read a stream that a product closed. Only a final event that names a known status counts.
pub fn of_stream(raw: &str) -> Verdict {
    let Some((_, end)) = final_event(raw) else {
        let reason = "The product stopped answering before it said how the run ended. It may still have done something.";
        return Verdict::new(UNCERTAIN, reason);
    };
    let started = events(raw).find(|(name, _)| *name == "run_started");
    if started.is_some_and(|(_, started)| started["run_id"] != end["run_id"]) {
        return Verdict::new(UNCERTAIN, "The product reported the end of another run.");
    }
    of_ending(&end)
}

/// Read how a run ended, whether it comes from the stream or was asked for later.
pub fn of_ending(end: &Value) -> Verdict {
    let status = end["status"].as_str().unwrap_or_default();
    let reason = match end["reason"].as_str().unwrap_or_default() {
        "" => format!("The product reported `{status}` without a reason."),
        reason => reason.to_string(),
    };
    match status {
        "done" | "partial" | "no_candidates" => Verdict::new(DISPATCHED, ""),
        "busy" | "refused" | "held" | "stale" | "skipped" => Verdict::new(REFUSED, reason),
        // A person ended it early. It counts if something came of it, and is not tried again.
        "cancelled" if end["total_fixed"].as_u64() > Some(0) => Verdict::new(DISPATCHED, ""),
        "cancelled" => Verdict::new(REFUSED, reason),
        "failed" | "interrupted" => Verdict::new(FAILED, reason),
        "uncertain" => Verdict::new(UNCERTAIN, reason),
        _ => Verdict::new(
            UNCERTAIN,
            format!("The product ended the run with an unknown status, `{status}`."),
        ),
    }
}

/// What to charge for a dispatch, or None if it cost nothing.
///
/// A cost that is not known counts as everything that was reserved, because the product may have
/// spent it and may still be waiting for an answer that it has to pay for.
pub fn charged_cents(event: &ProductActionEvent, reserved_cents: u64) -> Option<u64> {
    let answer = answer(&event.response_json);
    let named = ["cost", "cost_usd", "total_cost_usd"]
        .iter()
        .find_map(|key| answer.get(key)?.as_f64())
        .filter(|cost| cost.is_finite() && *cost >= 0.0)
        .map(|cost| (cost * 100.0).ceil() as u64);
    match event.status.as_str() {
        // It was working when it was interrupted, so it did spend something.
        _ if answer["status"] == "interrupted" => named.or(Some(reserved_cents)),
        DISPATCHED | UNCERTAIN => named.or(Some(reserved_cents)),
        _ => named.filter(|cents| *cents > 0),
    }
}

/// Where the work stands after a dispatch.
pub fn lifecycle(action_id: &str, event: &ProductActionEvent) -> WorkLifecycle {
    let now = chrono::Utc::now();
    let at = now.to_rfc3339();
    let answer = answer(&event.response_json);
    let reason = event.error.clone();
    let retryable = answer["retry"] == true;
    let next_attempt_at = retryable.then(|| (now + chrono::Duration::minutes(5)).to_rfc3339());
    match event.status.as_str() {
        DISPATCHED => done(action_id, &event.id, &answer, at),
        REFUSED if answer["status"] == "stale" => WorkLifecycle::Abandoned {
            reason,
            abandoned_at: at,
        },
        REFUSED => WorkLifecycle::Blocked {
            reason,
            blocked_at: at,
            retryable,
            next_attempt_at,
        },
        UNCERTAIN if can_be_asked(&event.product_slug) => WorkLifecycle::Dispatched {
            action_event_id: event.id.clone(),
            receiving_run_id: None,
            dispatched_at: at,
        },
        _ => WorkLifecycle::Failed {
            reason,
            failed_at: at,
            retryable,
            next_attempt_at,
        },
    }
}

/// Where the work stands if the product could not say it in all that time.
pub fn never_known(event: &ProductActionEvent) -> WorkLifecycle {
    WorkLifecycle::Failed {
        reason: format!("Nobody could find out how this ended. {}", event.error),
        failed_at: chrono::Utc::now().to_rfc3339(),
        retryable: false,
        next_attempt_at: None,
    }
}

/// The run that the product says it made for a dispatch. That run has the outcome, and the
/// dispatch is only the record of asking for it.
pub fn run_made_by(event: &ProductActionEvent) -> Option<String> {
    find_string(&answer(&event.response_json), RUN_IDS)
}

/// What happened to a dispatch, in the words of a run. An accepted request did not
/// necessarily end well, so it is only complete when the product said so.
pub fn dispatch_status(event: &ProductActionEvent) -> &str {
    let raw = event.response_json.get("raw").and_then(Value::as_str);
    match event.status.as_str() {
        DISPATCHED if raw.and_then(final_event).is_some() => "completed",
        UNCERTAIN => "outcome_unknown",
        status => status,
    }
}

fn done(action_id: &str, event_id: &str, answer: &Value, at: String) -> WorkLifecycle {
    if let Some(pr_url) = find_string(answer, &["pr_url", "html_url"]) {
        return WorkLifecycle::Shipped {
            pr_url,
            shipped_at: at,
        };
    }
    let receiving_run_id = find_string(answer, RUN_IDS);
    let created_changes = answer["total_fixed"].as_u64().unwrap_or(0) > 0;
    if action_id == "run" && created_changes && receiving_run_id.is_some() {
        return WorkLifecycle::Dispatched {
            action_event_id: event_id.to_owned(),
            receiving_run_id,
            dispatched_at: at,
        };
    }
    let outcome = match action_id {
        _ if answer["status"] == "no_candidates" => "nothing_to_do",
        "dry_run" => "assessed",
        _ => "completed",
    };
    WorkLifecycle::Completed {
        outcome: outcome.into(),
        completed_at: at,
    }
}

fn find_string(value: &Value, keys: &[&str]) -> Option<String> {
    match value {
        Value::Object(values) => {
            let named = keys.iter().filter_map(|key| values.get(*key)?.as_str());
            named
                .map(str::to_owned)
                .find(|found| !found.trim().is_empty())
                .or_else(|| values.values().find_map(|value| find_string(value, keys)))
        }
        Value::Array(values) => values.iter().find_map(|value| find_string(value, keys)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const LOG: &str = "event: log\ndata: {\"msg\":\"working\",\"status\":\"done\"}\n\n";

    fn stream(end: Value) -> String {
        format!("event: run_started\ndata: {{\"run_id\":\"r1\"}}\n\n{LOG}: keep-alive\n\nevent: done\ndata: {end}\n\n")
    }

    /// The whole way from the product's text to the status, the state of the work and its cost.
    fn settle(action: &str, raw: &str) -> (String, WorkLifecycle, Option<u64>) {
        let verdict = of_stream(raw);
        let event = serde_json::from_value(json!({
            "id": "evt", "product_slug": "repo-reaper", "action_id": action, "action_label": "",
            "method": "POST", "path": "/run", "target_url": "", "status": verdict.status,
            "remote_status": 200, "request_json": null, "response_json": { "raw": raw },
            "error": verdict.reason, "created_at": "",
        }));
        let event = event.unwrap();
        let cents = charged_cents(&event, ESTIMATED_AI_CENTS);
        (verdict.status.into(), lifecycle(action, &event), cents)
    }

    #[test]
    fn each_ending_shows_as_itself() {
        let end = |status: &str, fixed: u64, retry: bool| {
            stream(json!({
                "status": status, "total_fixed": fixed, "total_attempted": 1, "run_id": "r1",
                "cost": 0.021, "reason": "because", "retry": retry,
            }))
        };
        for (action, raw, status, state, cents) in [
            (
                "run",
                end("done", 1, false),
                DISPATCHED,
                "dispatched",
                Some(3),
            ),
            (
                "run",
                end("partial", 1, false),
                DISPATCHED,
                "dispatched",
                Some(3),
            ),
            (
                "run",
                end("no_candidates", 0, false),
                DISPATCHED,
                "completed",
                Some(3),
            ),
            (
                "dry_run",
                end("done", 0, false),
                DISPATCHED,
                "completed",
                Some(3),
            ),
            ("run", end("failed", 0, false), FAILED, "failed", Some(3)),
            (
                "run",
                end("interrupted", 0, true),
                FAILED,
                "failed",
                Some(3),
            ),
            ("run", end("skipped", 0, false), REFUSED, "blocked", Some(3)),
            ("run", end("held", 0, false), REFUSED, "blocked", Some(3)),
            ("run", end("stale", 0, false), REFUSED, "abandoned", Some(3)),
            (
                "run",
                end("cancelled", 0, false),
                REFUSED,
                "blocked",
                Some(3),
            ),
            (
                "run",
                end("splendid", 0, false),
                UNCERTAIN,
                "dispatched",
                Some(3),
            ),
            ("run", LOG.to_string(), UNCERTAIN, "dispatched", Some(100)),
            ("run", String::new(), UNCERTAIN, "dispatched", Some(100)),
        ] {
            let (seen, lifecycle, charged) = settle(action, &raw);
            assert_eq!(
                (seen.as_str(), lifecycle.kind(), charged),
                (status, state, cents),
                "{raw}"
            );
        }
    }

    #[test]
    fn an_accepted_request_is_not_called_complete() {
        let mut event: ProductActionEvent = serde_json::from_value(json!({
            "id": "evt", "product_slug": "repo-reaper", "action_id": "run", "action_label": "",
            "method": "POST", "path": "/run", "target_url": "", "status": DISPATCHED,
            "remote_status": 200, "request_json": null, "response_json": { "ok": true },
            "error": "", "created_at": "",
        }))
        .unwrap();
        assert_eq!(dispatch_status(&event), "dispatched");
        assert_eq!(run_made_by(&event), None);
        event.response_json = json!({ "raw": stream(json!({ "status": "done", "run_id": "r1" })) });
        assert_eq!(dispatch_status(&event), "completed");
        assert_eq!(run_made_by(&event).as_deref(), Some("r1"));
        event.status = UNCERTAIN.into();
        assert_eq!(dispatch_status(&event), "outcome_unknown");
    }

    #[test]
    fn a_busy_product_is_asked_again_and_costs_nothing() {
        let raw = "event: error\ndata: {\"msg\":\"active\"}\n\nevent: done\ndata: {\"status\":\"busy\",\"reason\":\"active\",\"retry\":true,\"cost\":0.0}\n\n";
        let (status, lifecycle, cents) = settle("run", raw);
        assert_eq!((status.as_str(), cents), (REFUSED, None));
        assert!(matches!(
            lifecycle,
            WorkLifecycle::Blocked { retryable: true, next_attempt_at: Some(_), reason, .. } if reason == "active"
        ));
    }

    #[test]
    fn unknown_work_waits_only_for_a_product_that_can_be_asked() {
        let mut event: ProductActionEvent = serde_json::from_value(json!({
            "id": "evt", "product_slug": "repo-reaper", "action_id": "run", "action_label": "",
            "method": "POST", "path": "/run", "target_url": "", "status": UNCERTAIN,
            "remote_status": null, "request_json": null, "response_json": null,
            "error": "cut off", "created_at": "",
        }))
        .unwrap();
        assert!(matches!(
            lifecycle("run", &event),
            WorkLifecycle::Dispatched { receiving_run_id: None, action_event_id, .. } if action_event_id == "evt"
        ));
        event.product_slug = "signal-hive".into();
        assert_eq!(lifecycle("run", &event).kind(), "failed");
        event.status = FAILED.into();
        event.response_json = json!({ "status": "interrupted", "retry": true });
        assert_eq!(charged_cents(&event, 250), Some(250));
    }

    #[test]
    fn a_stream_cannot_end_another_run() {
        let raw = stream(json!({"status": "done", "run_id": "r2", "total_fixed": 1}));
        assert_eq!(of_stream(&raw).status, UNCERTAIN);
        let cut = &raw[..raw.len() - 9];
        assert_eq!(of_stream(cut).status, UNCERTAIN);
    }
}
