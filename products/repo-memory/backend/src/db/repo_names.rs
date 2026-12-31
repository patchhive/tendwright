// db/repo_names.rs - One spelling for each repository

use rusqlite::Connection;

/// GitHub ignores case in repository names, and older versions saved them as typed. When
/// a memory was curated under two spellings, the newest choice is kept.
pub(super) fn ignore_repo_case(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        r#"
        BEGIN IMMEDIATE;
        DELETE FROM memory_curations WHERE EXISTS (
          SELECT 1 FROM memory_curations other
          WHERE lower(other.repo) = lower(memory_curations.repo)
            AND other.memory_ref = memory_curations.memory_ref
            AND (other.updated_at, other.rowid)
              > (memory_curations.updated_at, memory_curations.rowid));
        UPDATE memory_curations SET repo = lower(repo) WHERE repo <> lower(repo);
        UPDATE memory_runs SET repo = lower(repo) WHERE repo <> lower(repo);
        UPDATE memory_entries SET repo = lower(repo) WHERE repo <> lower(repo);
        UPDATE failguard_candidates SET repo = lower(repo) WHERE repo <> lower(repo);
        UPDATE failguard_guardrails SET repo = lower(repo) WHERE repo <> lower(repo);
        UPDATE failguard_matches SET repo = lower(repo) WHERE repo <> lower(repo);
        COMMIT;
        "#,
    )
}
