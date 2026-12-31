// db/candidates.rs - Which failures a FailGuard candidate has already counted

use std::collections::HashSet;

use rusqlite::{params, Connection};

use crate::models::FailGuardCandidate;

use super::{connect, decode_failguard_candidate, serialize_interpretation};

/// Older versions kept only the latest source of a candidate, so that one is carried over.
pub(super) fn init_incidents(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS failguard_incidents (
          candidate_id TEXT NOT NULL,
          incident_ref TEXT NOT NULL,
          PRIMARY KEY (candidate_id, incident_ref)
        );
        INSERT OR IGNORE INTO failguard_incidents (candidate_id, incident_ref)
        SELECT id, source_ref FROM failguard_candidates
        WHERE source_ref <> ''
          AND id NOT IN (SELECT candidate_id FROM failguard_incidents);
        "#,
    )
}

/// Every candidate for the same failure, with the newest decision first.
pub fn related_failguard_candidates(
    repo: &str,
    correlation_key: &str,
) -> rusqlite::Result<Vec<FailGuardCandidate>> {
    let conn = connect()?;
    let mut stmt = conn.prepare(
        r#"
        SELECT
          id, repo, source_type, source_ref, title, outcome, lesson, prevention,
          affected_paths_json, evidence_json, confidence, correlation_key, occurrence_count,
          status, memory_ref, resolution_note, created_at, updated_at, last_seen_at,
          recurrence_of, interpretation_json
        FROM failguard_candidates
        WHERE repo = ?1 AND correlation_key = ?2
        ORDER BY julianday(updated_at) DESC, rowid DESC
        "#,
    )?;
    let rows = stmt.query_map(params![repo, correlation_key], decode_failguard_candidate)?;
    rows.collect()
}

/// Returns whether the incident is new to this candidate. A report that does not say
/// where it came from always is.
pub fn record_failguard_incident(candidate_id: &str, incident: &str) -> rusqlite::Result<bool> {
    if incident.is_empty() {
        return Ok(true);
    }
    let added = connect()?.execute(
        "INSERT OR IGNORE INTO failguard_incidents (candidate_id, incident_ref) VALUES (?1, ?2)",
        params![candidate_id, incident],
    )?;
    Ok(added > 0)
}

pub fn failguard_incident_seen(candidate_id: &str, incident: &str) -> rusqlite::Result<bool> {
    connect()?.query_row(
        r#"
        SELECT EXISTS (SELECT 1 FROM failguard_incidents
                       WHERE candidate_id = ?1 AND incident_ref = ?2)
        "#,
        params![candidate_id, incident],
        |row| row.get(0),
    )
}

pub fn failguard_incidents(candidate_id: &str) -> rusqlite::Result<HashSet<String>> {
    let conn = connect()?;
    let mut stmt =
        conn.prepare("SELECT incident_ref FROM failguard_incidents WHERE candidate_id = ?1")?;
    let rows = stmt.query_map(params![candidate_id], |row| row.get(0))?;
    rows.collect()
}

/// Saves only the interpretation. Other reports may have changed the candidate while the
/// AI was answering.
pub fn save_failguard_interpretation(candidate: &FailGuardCandidate) -> rusqlite::Result<()> {
    connect()?.execute(
        "UPDATE failguard_candidates SET interpretation_json = ?2 WHERE id = ?1",
        params![candidate.id, serialize_interpretation(candidate)?],
    )?;
    Ok(())
}
