//! Finds saved records by the words in them: work items, repositories and pull requests.
//! It reads the tables that already exist and keeps no index of its own.

use rusqlite::{params_from_iter, Connection};
use serde::Serialize;

use super::connect;

/// How many records of one kind an answer holds. The rest are counted.
pub const SHOWN: usize = 6;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Found {
    /// The record's own name: a work item, a repository, the address of a pull request, a run.
    pub id: String,
    pub title: String,
    /// The saved state, or an empty text when none was saved.
    pub state: String,
    pub product: Option<String>,
    /// How many work items a repository has.
    pub work_items: Option<u64>,
    pub at: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct FoundKind {
    /// Newest first.
    pub items: Vec<Found>,
    pub total: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct FoundRecords {
    pub work_items: FoundKind,
    pub repositories: FoundKind,
    pub pull_requests: FoundKind,
}

// Each query names: id, title, state, product, work_items, at, and the text that is searched.
// JSON that cannot be read leaves out only what it holds.
const WORK_ITEMS: &str = "
  SELECT id, repository || ', ' || subject_ref AS title, state_kind AS state,
         json_extract(proposal, '$.proposed_dispatch.product_slug') AS product,
         NULL AS work_items, updated_at AS at,
         id || ' ' || repository || ' ' || subject_ref || ' ' || kind || ' '
         || coalesce(json_extract(proposal, '$.rationale'), '') || ' '
         || coalesce(json_extract(proposal, '$.proposed_dispatch.product_slug'), '') || ' '
         || coalesce(json_extract(proposal, '$.origin.run_id'), '') || ' '
         || coalesce(json_extract(life, '$.receiving_run_id'), '') || ' '
         || coalesce(json_extract(life, '$.pr_url'), '') AS text
  FROM (SELECT *, CASE WHEN json_valid(proposal_json) THEN proposal_json ELSE '{}' END AS proposal,
               CASE WHEN json_valid(state_json) THEN state_json ELSE '{}' END AS life
        FROM hive_core_work_items)";

const REPOSITORIES: &str = "
  SELECT lower(repository) AS id, max(repository) AS title, '' AS state, NULL AS product,
         sum(work) AS work_items, max(at) AS at, max(repository) AS text
  FROM (SELECT repository, 1 AS work, updated_at AS at FROM hive_core_work_items
        UNION ALL SELECT repository, 0, updated_at FROM repository_policies
        UNION ALL SELECT repository, 0, updated_at FROM pr_budget_reservations
        UNION ALL SELECT repository, 0, updated_at FROM hive_core_maintainer_engagements)
  WHERE repository <> '' GROUP BY lower(repository)";

const PULL_REQUESTS: &str = "
  SELECT url AS id, max(repository) AS title,
         coalesce((SELECT outcome_kind FROM hive_core_work_outcomes WHERE pr_url = url
                   ORDER BY observed_at DESC LIMIT 1), '') AS state,
         max(product) AS product, NULL AS work_items, max(at) AS at,
         url || ' ' || max(repository) || ' ' || max(product) AS text
  FROM (SELECT pr_url AS url, repository, product_slug AS product, updated_at AS at FROM pr_budget_reservations
        UNION ALL SELECT pr_url, repository, product_slug, observed_at FROM hive_core_work_outcomes
        UNION ALL SELECT artifact_url, repository, owner_product, created_at
                  FROM hive_core_owned_github_artifacts WHERE artifact_kind = 'pull_request')
  WHERE url <> '' GROUP BY url";

/// The records that hold every word. The words are text, never a pattern.
pub fn search_records(words: &[String]) -> rusqlite::Result<FoundRecords> {
    read(&*connect()?, words)
}

pub(super) fn read(conn: &Connection, words: &[String]) -> rusqlite::Result<FoundRecords> {
    Ok(FoundRecords {
        work_items: find(conn, WORK_ITEMS, words)?,
        repositories: find(conn, REPOSITORIES, words)?,
        pull_requests: find(conn, PULL_REQUESTS, words)?,
    })
}

fn find(conn: &Connection, records: &str, words: &[String]) -> rusqlite::Result<FoundKind> {
    let every_word = vec!["instr(lower(text), lower(?)) > 0"; words.len()].join(" AND ");
    let mut statement = conn.prepare(&format!(
        "SELECT id, title, state, product, work_items, at, count(*) OVER ()
         FROM ({records}) WHERE {every_word} ORDER BY at DESC, id LIMIT {SHOWN}"
    ))?;
    let mut total = 0;
    let rows = statement.query_map(params_from_iter(words), |row| {
        total = row.get(6)?;
        Ok(Found {
            id: row.get(0)?,
            title: row.get(1)?,
            state: row.get(2)?,
            product: row.get(3)?,
            work_items: row.get(4)?,
            at: row.get(5)?,
        })
    })?;
    let items = rows.collect::<rusqlite::Result<_>>()?;
    Ok(FoundKind { items, total })
}
