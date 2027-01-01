//! Everything HiveCore saved about one work item, read from the records that already exist.
//! It is no second ledger: nothing is written here.

use rusqlite::{params, Connection};
use serde::Serialize;
use serde_json::Value;

use super::{connect, load_work_item_by_id, raw_json};
use crate::{
    conductor::{WorkItem, WorkLifecycle},
    models::ProductActionEvent,
    verdict,
};

/// The newest entries that an answer holds. A schedule can report the same problem for months.
const MAX_ENTRIES: u32 = 500;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct HistoryEntry {
    pub at: String,
    /// The name of the saved event, such as `claimed`, `approval_granted` or `outcome_observed`.
    pub kind: String,
    /// A reason, an outcome or a short text, as it was saved. Empty when there was none.
    pub detail: String,
    /// The product that did it or was asked, when the record names one.
    pub product: Option<String>,
    pub run_id: Option<String>,
    pub url: Option<String>,
}

/// What one try was allowed to spend on AI, and what it did spend.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct AiUse {
    pub at: String,
    pub reserved_cents: u64,
    /// Unknown while it runs, and when nobody could find out.
    pub actual_cents: Option<u64>,
    pub state: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkHistory {
    pub item: WorkItem,
    /// Oldest first.
    pub entries: Vec<HistoryEntry>,
    /// Older entries exist and were left out.
    pub older_left_out: bool,
    pub ai: Vec<AiUse>,
}

impl WorkHistory {
    /// The runs that worked on this item, oldest first.
    pub fn runs(&self) -> Vec<(String, String)> {
        let mut runs: Vec<(String, String)> = Vec::new();
        for entry in &self.entries {
            if let (Some(product), Some(run)) = (&entry.product, &entry.run_id) {
                let found = product == &self.item.proposal.proposed_dispatch.product_slug;
                let run = (product.clone(), run.clone());
                if found && !runs.contains(&run) {
                    runs.push(run);
                }
            }
        }
        runs
    }
}

pub fn work_history(id: &str) -> rusqlite::Result<Option<WorkHistory>> {
    read(&*connect()?, id)
}

pub(super) fn read(conn: &Connection, id: &str) -> rusqlite::Result<Option<WorkHistory>> {
    let Some(item) = load_work_item_by_id(conn, id)? else {
        return Ok(None);
    };
    let mut entries = item_events(conn, &item)?;
    let older_left_out = entries.len() > MAX_ENTRIES as usize;
    entries.truncate(MAX_ENTRIES as usize);
    let mut runs: Vec<String> = entries.iter().filter_map(|e| e.run_id.clone()).collect();
    if let WorkLifecycle::Dispatched {
        receiving_run_id: Some(run),
        ..
    } = &item.lifecycle
    {
        runs.push(run.clone());
    }
    runs.sort();
    runs.dedup();
    entries.extend(approvals(conn, id)?);
    let mut urls = Vec::new();
    for run in &runs {
        for (opened, url) in opened(conn, &item, run)? {
            urls.push(url);
            entries.push(opened);
        }
    }
    if let WorkLifecycle::Shipped { pr_url, .. } = &item.lifecycle {
        urls.push(pr_url.clone());
    }
    let sql = "SELECT pr_url FROM hive_core_work_outcomes WHERE work_item_id = ?1 AND pr_url <> ''";
    let saved = conn
        .prepare(sql)?
        .query_map([id], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    urls.extend(saved);
    urls.sort();
    urls.dedup();
    for url in &urls {
        entries.extend(messages(conn, url)?);
    }
    // The dates come from several writers, so they are compared as times and not as text.
    entries.sort_by_key(|entry| {
        chrono::DateTime::parse_from_rfc3339(&entry.at).map_or(i64::MIN, |at| at.timestamp_millis())
    });
    let ai = ai_use(conn, id)?;
    Ok(Some(WorkHistory {
        item,
        entries,
        older_left_out,
        ai,
    }))
}

/// Newest first, with one more than the limit, which shows that there are older ones.
fn item_events(conn: &Connection, item: &WorkItem) -> rusqlite::Result<Vec<HistoryEntry>> {
    let mut statement = conn.prepare(
        "SELECT event, evidence_json, created_at FROM (
           SELECT event, evidence_json, created_at, id FROM hive_core_work_item_events
           WHERE work_item_id = ?1
           UNION ALL
           SELECT event_kind, evidence_json, created_at, 0 FROM hive_core_suite_events
           WHERE entity_kind = 'work_item' AND entity_id = ?1 AND event_kind LIKE 'failguard_%'
         ) ORDER BY created_at DESC, id DESC LIMIT ?2",
    )?;
    let rows = statement.query_map(params![item.id, MAX_ENTRIES + 1], |row| {
        let evidence = raw_json(row.get(1)?);
        Ok(entry(item, row.get(0)?, &evidence, row.get(2)?))
    })?;
    rows.collect()
}

fn entry(item: &WorkItem, kind: String, evidence: &Value, at: String) -> HistoryEntry {
    let text = |value: &Value| {
        value
            .as_str()
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let dispatch: Option<ProductActionEvent> =
        serde_json::from_value(evidence["event"].clone()).ok();
    let receiver = &item.proposal.proposed_dispatch.product_slug;
    let source = &evidence["source"];
    let product = text(&source["product_slug"])
        .or_else(|| dispatch.as_ref().map(|_| receiver.clone()))
        .or_else(|| kind.starts_with("failguard_").then(|| "repo-memory".into()));
    let detail = dispatch
        .as_ref()
        .and_then(|event| text(&event.error.clone().into()))
        .or_else(|| text(&evidence["reason"]))
        .or_else(|| text(&evidence["error"]))
        .or_else(|| text(&evidence["outcome"]))
        .unwrap_or_default();
    HistoryEntry {
        at,
        detail: match text(&evidence["outcome"]) {
            Some(outcome) if kind == "outcome_observed" => outcome,
            _ => detail,
        },
        run_id: text(&source["run_id"])
            .or_else(|| dispatch.as_ref().and_then(verdict::run_made_by)),
        url: text(&evidence["pr_url"]),
        product,
        kind,
    }
}

/// The decisions about the approval. That it was asked for and used shows in the work's own events.
fn approvals(conn: &Connection, id: &str) -> rusqlite::Result<Vec<HistoryEntry>> {
    let mut statement = conn.prepare(
        "SELECT log.event, log.reason, log.created_at, record.product_slug
         FROM approval_events AS log JOIN approval_records AS record ON record.id = log.approval_id
         WHERE json_extract(record.subject_json, '$.origin.work_item_id') = ?1
           AND log.event NOT IN ('pending', 'consuming', 'consumed')
         ORDER BY log.id DESC LIMIT ?2",
    )?;
    let rows = statement.query_map(params![id, MAX_ENTRIES], |row| {
        Ok(HistoryEntry {
            kind: format!("approval_{}", row.get::<_, String>(0)?),
            detail: row.get(1)?,
            at: row.get(2)?,
            product: row.get(3)?,
            run_id: None,
            url: None,
        })
    })?;
    rows.collect()
}

/// The pull requests that a run opened for this repository.
fn opened(
    conn: &Connection,
    item: &WorkItem,
    run: &str,
) -> rusqlite::Result<Vec<(HistoryEntry, String)>> {
    let mut statement = conn.prepare(
        "SELECT log.created_at, slot.product_slug, slot.pr_url
         FROM pr_budget_reservations AS slot
         JOIN pr_budget_events AS log ON log.reservation_id = slot.id AND log.event_type = 'committed'
         WHERE slot.run_id = ?1 AND lower(slot.repository) = lower(?2) AND slot.pr_url <> ''",
    )?;
    let repository = &item.proposal.identity.repository;
    let rows = statement.query_map(params![run, repository], |row| {
        let url: String = row.get(2)?;
        let entry = HistoryEntry {
            at: row.get(0)?,
            kind: "pull_request_opened".into(),
            detail: String::new(),
            product: row.get(1)?,
            run_id: Some(run.to_owned()),
            url: Some(url.clone()),
        };
        Ok((entry, url))
    })?;
    rows.collect()
}

/// What people wrote on the pull request: comments and reviews.
fn messages(conn: &Connection, url: &str) -> rusqlite::Result<Vec<HistoryEntry>> {
    let mut statement = conn.prepare(
        "SELECT event_name, author_login, received_at, owner_product, artifact_url
         FROM hive_core_maintainer_engagements WHERE lower(artifact_url) = lower(?1)
         ORDER BY received_at DESC LIMIT ?2",
    )?;
    let rows = statement.query_map(params![url, MAX_ENTRIES], |row| {
        let event: String = row.get(0)?;
        let review = event.contains("review");
        Ok(HistoryEntry {
            kind: if review { "review" } else { "comment" }.into(),
            detail: row.get(1)?,
            at: row.get(2)?,
            product: row.get(3)?,
            run_id: None,
            url: row.get(4)?,
        })
    })?;
    rows.collect()
}

fn ai_use(conn: &Connection, id: &str) -> rusqlite::Result<Vec<AiUse>> {
    let mut statement = conn.prepare(
        "SELECT created_at, reserved_cents, actual_cents, state_kind
         FROM hive_core_ai_budget_reservations WHERE work_item_id = ?1
         ORDER BY created_at DESC LIMIT ?2",
    )?;
    let rows = statement.query_map(params![id, MAX_ENTRIES], |row| {
        let state: String = row.get(3)?;
        let actual: u32 = row.get(2)?;
        Ok(AiUse {
            at: row.get(0)?,
            reserved_cents: row.get::<_, u32>(1)?.into(),
            actual_cents: match state.as_str() {
                "committed" => Some(actual.into()),
                "released" => Some(0),
                _ => None,
            },
            state,
        })
    })?;
    rows.collect()
}
