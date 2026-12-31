// db/guardrails.rs - Retiring, restoring and repairing FailGuard guardrails

use patchhive_product_core::lesson_guard::LessonGuard;
use rusqlite::{params, Connection, OptionalExtension};

use crate::models::FailGuardGuardrail;

use super::{connect, decode_failguard_guardrail};

pub fn get_failguard_guardrail(id: &str) -> rusqlite::Result<Option<FailGuardGuardrail>> {
    connect()?
        .query_row(
            r#"
            SELECT id, repo, candidate_id, memory_ref, title, prevention,
                   affected_paths_json, suggestions_json, status, match_count,
                   last_matched_at, recurrence_count, last_recurred_at, created_at, updated_at,
                   guard_json
            FROM failguard_guardrails
            WHERE id = ?1
            "#,
            params![id],
            decode_failguard_guardrail,
        )
        .optional()
}

/// Empty text stands for a lesson without a guard.
pub(super) fn guard_json(guard: Option<&LessonGuard>) -> String {
    guard
        .and_then(|guard| serde_json::to_string(guard).ok())
        .unwrap_or_default()
}

pub fn set_guard(id: &str, guard: Option<&LessonGuard>) -> rusqlite::Result<()> {
    connect()?.execute(
        "UPDATE failguard_guardrails SET guard_json = ?2, updated_at = ?3 WHERE id = ?1",
        params![id, guard_json(guard), chrono::Utc::now().to_rfc3339()],
    )?;
    Ok(())
}

/// A lesson's guardrail is active exactly while its memory is not suppressed.
pub(super) fn follow_memory_curation(
    conn: &Connection,
    repo: &str,
    memory_ref: &str,
    disposition: &str,
) -> rusqlite::Result<()> {
    let status = if disposition == "suppressed" {
        "retired"
    } else {
        "active"
    };
    conn.execute(
        r#"
        UPDATE failguard_guardrails
        SET status = ?3, updated_at = ?4
        WHERE repo = ?1 AND memory_ref = ?2 AND status <> ?3
        "#,
        params![repo, memory_ref, status, chrono::Utc::now().to_rfc3339()],
    )?;
    Ok(())
}

/// Repairs rows saved before guardrails had their own references. One could take over
/// another repository's row, and suppressing a memory left its guardrail active.
pub fn repair_failguard_guardrails() -> rusqlite::Result<()> {
    let conn = connect()?;
    conn.execute_batch(
        r#"
        UPDATE failguard_guardrails
        SET repo = (SELECT c.repo FROM failguard_candidates c
                    WHERE c.id = failguard_guardrails.candidate_id)
        WHERE EXISTS (SELECT 1 FROM failguard_candidates c
                      WHERE c.id = failguard_guardrails.candidate_id
                        AND c.repo <> failguard_guardrails.repo);

        UPDATE failguard_guardrails
        SET status = 'retired'
        WHERE status = 'active'
          AND EXISTS (SELECT 1 FROM memory_curations mc
                      WHERE mc.repo = failguard_guardrails.repo
                        AND mc.memory_ref = failguard_guardrails.memory_ref
                        AND mc.disposition = 'suppressed');
        "#,
    )
}

pub fn memory_is_suppressed(repo: &str, memory_ref: &str) -> rusqlite::Result<bool> {
    connect()?.query_row(
        r#"
        SELECT EXISTS (SELECT 1 FROM memory_curations
                       WHERE repo = ?1 AND memory_ref = ?2 AND disposition = 'suppressed')
        "#,
        params![repo, memory_ref],
        |row| row.get(0),
    )
}
