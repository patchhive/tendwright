use anyhow::Result;
use chrono::Utc;
use patchhive_product_core::history::{json_column, read_rows, HistoryResult, Rows};
use rusqlite::{params, Connection, OptionalExtension};

use crate::models::{
    consolidate_scan_warnings, RepoSignal, ScanHistoryItem, ScanParams, ScanRecord, ScanSummary,
    ScanTimeline, ScanTimelinePoint, ScoreFactor,
};

use super::schema::connect;

fn normalized_signature_parts(values: &[String]) -> Vec<String> {
    let mut parts = values
        .iter()
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>();
    parts.sort();
    parts.dedup();
    parts
}

pub fn params_signature(params: &ScanParams) -> String {
    if let Some(repository) = params.direct_repository() {
        return serde_json::json!({
            "target_selection_mode": "direct",
            "repository": repository,
            "issues_per_repo": params.issues_per_repo,
            "stale_days": params.stale_days,
        })
        .to_string();
    }

    serde_json::json!({
        "search_query": params.search_query.trim().to_ascii_lowercase(),
        "topics": normalized_signature_parts(&params.topics),
        "languages": normalized_signature_parts(&params.languages),
        "min_stars": params.min_stars,
        "max_repos": params.max_repos,
        "issues_per_repo": params.issues_per_repo,
        "stale_days": params.stale_days,
    })
    .to_string()
}

pub(crate) fn total_signal_count(repos: &[RepoSignal]) -> u32 {
    repos
        .iter()
        .map(|repo| repo.score_breakdown.len() as u32)
        .sum()
}

pub fn save_scan(
    params_in: &ScanParams,
    repos: &[RepoSignal],
    warnings: &[String],
    trigger_type: &str,
    schedule_name: Option<&str>,
) -> Result<ScanRecord> {
    let id = uuid::Uuid::new_v4().to_string();
    let created_at = Utc::now().to_rfc3339();
    let params_signature = params_signature(params_in);
    let summary = ScanSummary {
        total_repos: repos.len() as u32,
        total_signals: total_signal_count(repos),
        top_repo: repos
            .first()
            .map(|repo| repo.full_name.clone())
            .unwrap_or_else(|| "none".into()),
    };

    let record = ScanRecord {
        id: id.clone(),
        created_at: created_at.clone(),
        params: params_in.clone(),
        target_selection_mode: params_in.target_selection_mode(),
        summary: summary.clone(),
        repos: repos.to_vec(),
        warnings: consolidate_scan_warnings(warnings),
        trigger_type: trigger_type.to_string(),
        schedule_name: schedule_name.map(|value| value.to_string()),
        trend: None,
    };

    let conn = connect()?;
    let tx = conn.unchecked_transaction()?;

    tx.execute(
        r#"
        INSERT INTO scans (
            id, created_at, params_signature, warnings_json, trigger_type, schedule_name,
            search_query, topics_json, languages_json,
            min_stars, max_repos, issues_per_repo, stale_days,
            total_repos, total_signals, top_repo
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
        "#,
        params![
            record.id,
            record.created_at,
            params_signature,
            serde_json::to_string(&record.warnings)?,
            record.trigger_type,
            record.schedule_name,
            record.params.search_query,
            serde_json::to_string(&record.params.topics)?,
            serde_json::to_string(&record.params.languages)?,
            record.params.min_stars,
            record.params.max_repos,
            record.params.issues_per_repo,
            record.params.stale_days,
            record.summary.total_repos,
            record.summary.total_signals,
            record.summary.top_repo,
        ],
    )?;

    for repo in repos {
        insert_repo_signal(&tx, &record.id, repo)?;
    }

    tx.commit()?;
    Ok(record)
}

pub(crate) fn insert_repo_signal(
    tx: &rusqlite::Transaction<'_>,
    scan_id: &str,
    repo: &RepoSignal,
) -> Result<()> {
    tx.execute(
        r#"
        INSERT INTO repo_signals (
            scan_id, repo_full_name, repo_url, description, language, stars,
            open_issues, sampled_issues, stale_issues, unlabeled_issues,
            stale_bug_issues, stale_high_comment_issues, duplicate_candidates_json,
            recurring_bug_clusters_json, todo_count, fixme_count, todo_available,
            fixme_available, priority_score, score_breakdown_json, summary,
            signals_json, issue_examples_json, warnings_json
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24)
        "#,
        params![
            scan_id,
            repo.full_name,
            repo.repo_url,
            repo.description,
            repo.language,
            repo.stars,
            repo.open_issues,
            repo.sampled_issues,
            repo.stale_issues,
            repo.unlabeled_issues,
            repo.stale_bug_issues,
            repo.stale_high_comment_issues,
            serde_json::to_string(&repo.duplicate_candidates)?,
            serde_json::to_string(&repo.recurring_bug_clusters)?,
            repo.todo_count,
            repo.fixme_count,
            repo.todo_available,
            repo.fixme_available,
            repo.priority_score,
            serde_json::to_string(&repo.score_breakdown)?,
            repo.summary,
            serde_json::to_string(&repo.signals)?,
            serde_json::to_string(&repo.issue_examples)?,
            serde_json::to_string(&repo.warnings)?,
        ],
    )?;
    Ok(())
}

pub fn list_scans() -> HistoryResult<Rows<ScanHistoryItem>> {
    let conn = connect()?;
    read_rows(
        &conn,
        r#"
        SELECT id, created_at, search_query, topics_json, languages_json,
               max_repos, total_repos, total_signals, top_repo, warnings_json, trigger_type, schedule_name
        FROM scans
        ORDER BY created_at DESC
        LIMIT 25
        "#,
        [],
        |row| {
            let search_query: String = row.get(2)?;
            let target_selection_mode = ScanParams {
                search_query: search_query.clone(),
                ..ScanParams::default()
            }
            .target_selection_mode();
            Ok(ScanHistoryItem {
                id: row.get(0)?,
                created_at: row.get(1)?,
                search_query,
                target_selection_mode,
                topics: json_column(row, 3)?,
                languages: json_column(row, 4)?,
                max_repos: row.get(5)?,
                total_repos: row.get(6)?,
                total_signals: row.get(7)?,
                top_repo: row.get(8)?,
                warning_count: consolidate_scan_warnings(&json_column::<Vec<String>>(row, 9)?).len()
                    as u32,
                trigger_type: row.get(10)?,
                schedule_name: row.get(11)?,
            })
        },
    )
}

/// Scores from before cut off everything above 100. Their parts were saved in full, so they
/// are worked out again, or a trend would compare two scales. Does nothing the second time.
pub(crate) fn weigh_old_scores(conn: &Connection) -> Result<()> {
    let rows = conn
        .prepare("SELECT rowid, score_breakdown_json, scan_id FROM repo_signals WHERE score_breakdown_json LIKE '%\"impact\"%' AND score_breakdown_json NOT LIKE '%\"max\"%'")?
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let transaction = conn.unchecked_transaction()?;
    let mut scans = std::collections::BTreeSet::new();
    for (row, saved, scan) in rows {
        let Ok(mut breakdown) = serde_json::from_str::<Vec<ScoreFactor>>(&saved) else {
            continue;
        };
        let score = crate::pipeline::weigh(&mut breakdown);
        transaction.execute(
            "UPDATE repo_signals SET priority_score = ?2, score_breakdown_json = ?3 WHERE rowid = ?1",
            rusqlite::params![row, score, serde_json::to_string(&breakdown)?],
        )?;
        scans.insert(scan);
    }
    // Repositories that were all cut off at 100 now differ, so another one may come first.
    for scan in scans {
        transaction.execute(
            "UPDATE scans SET top_repo = (SELECT repo_full_name FROM repo_signals WHERE scan_id = ?1
             ORDER BY priority_score DESC, stale_bug_issues DESC, stale_issues DESC, stars DESC, repo_full_name
             LIMIT 1) WHERE id = ?1",
            [scan],
        )?;
    }
    transaction.commit()?;
    Ok(())
}

pub fn get_scan(id: &str) -> Result<Option<ScanRecord>> {
    let conn = connect()?;

    let scan_row = conn.query_row(
        r#"
        SELECT created_at, search_query, topics_json, languages_json,
               min_stars, max_repos, issues_per_repo, stale_days,
               total_repos, total_signals, top_repo, warnings_json, trigger_type, schedule_name
        FROM scans
        WHERE id = ?1
        "#,
        params![id],
        |row| {
            let params = ScanParams {
                search_query: row.get(1)?,
                topics: json_column(row, 2)?,
                languages: json_column(row, 3)?,
                min_stars: row.get(4)?,
                max_repos: row.get(5)?,
                issues_per_repo: row.get(6)?,
                stale_days: row.get(7)?,
            };
            Ok(ScanRecord {
                id: id.to_string(),
                created_at: row.get(0)?,
                target_selection_mode: params.target_selection_mode(),
                params,
                summary: ScanSummary {
                    total_repos: row.get(8)?,
                    total_signals: row.get(9)?,
                    top_repo: row.get(10)?,
                },
                warnings: consolidate_scan_warnings(&json_column::<Vec<String>>(row, 11)?),
                repos: Vec::new(),
                trigger_type: row.get(12)?,
                schedule_name: row.get(13)?,
                trend: None,
            })
        },
    );

    let mut record = match scan_row {
        Ok(record) => record,
        Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
        Err(err) => return Err(err.into()),
    };

    let mut stmt = conn.prepare(
        r#"
        SELECT repo_full_name, repo_url, description, language, stars,
               open_issues, sampled_issues, stale_issues, unlabeled_issues,
               stale_bug_issues, stale_high_comment_issues, duplicate_candidates_json,
               recurring_bug_clusters_json, todo_count, fixme_count, todo_available,
               fixme_available, priority_score, score_breakdown_json, summary,
               signals_json, issue_examples_json, warnings_json
        FROM repo_signals
        WHERE scan_id = ?1
        ORDER BY priority_score DESC, stale_bug_issues DESC, stale_issues DESC, stars DESC, repo_full_name
        "#,
    )?;

    let rows = stmt.query_map(params![id], |row| {
        Ok(RepoSignal {
            full_name: row.get(0)?,
            repo_url: row.get(1)?,
            description: row.get(2)?,
            language: row.get(3)?,
            stars: row.get(4)?,
            open_issues: row.get(5)?,
            sampled_issues: row.get(6)?,
            stale_issues: row.get(7)?,
            unlabeled_issues: row.get(8)?,
            stale_bug_issues: row.get(9)?,
            stale_high_comment_issues: row.get(10)?,
            duplicate_candidates: json_column(row, 11)?,
            recurring_bug_clusters: json_column(row, 12)?,
            todo_count: row.get(13)?,
            fixme_count: row.get(14)?,
            todo_available: row.get(15)?,
            fixme_available: row.get(16)?,
            priority_score: row.get(17)?,
            score_breakdown: json_column(row, 18)?,
            summary: row.get(19)?,
            signals: json_column(row, 20)?,
            issue_examples: json_column(row, 21)?,
            warnings: json_column(row, 22)?,
            trend: None,
        })
    })?;

    for row in rows {
        record.repos.push(row?);
    }

    Ok(Some(record))
}

pub fn scan_timeline(id: &str, limit: usize) -> Result<Option<ScanTimeline>> {
    let conn = connect()?;
    let (signature, created_at): (String, String) = match conn.query_row(
        "SELECT params_signature, created_at FROM scans WHERE id = ?1",
        [id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    ) {
        Ok(values) => values,
        Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
        Err(err) => return Err(err.into()),
    };

    let mut stmt = conn.prepare(
        r#"
        SELECT s.id,
               s.created_at,
               s.total_repos,
               s.total_signals,
               s.top_repo,
               s.search_query,
               s.trigger_type,
               s.schedule_name,
               COALESCE((SELECT SUM(stale_issues) FROM repo_signals WHERE scan_id = s.id), 0) AS total_stale_issues,
               COALESCE((SELECT AVG(priority_score) FROM repo_signals WHERE scan_id = s.id), 0) AS avg_priority_score,
               COALESCE((SELECT MAX(priority_score) FROM repo_signals WHERE scan_id = s.id), 0) AS top_priority_score
        FROM scans s
        WHERE s.params_signature = ?1 AND s.created_at <= ?2
        ORDER BY s.created_at DESC
        LIMIT ?3
        "#,
    )?;

    let rows = stmt.query_map(params![signature, created_at, limit as i64], |row| {
        let target_selection_mode = ScanParams {
            search_query: row.get(5)?,
            ..ScanParams::default()
        }
        .target_selection_mode();
        Ok(ScanTimelinePoint {
            id: row.get(0)?,
            created_at: row.get(1)?,
            total_repos: row.get(2)?,
            total_signals: row.get(3)?,
            top_repo: row.get(4)?,
            target_selection_mode,
            trigger_type: row.get(6)?,
            schedule_name: row.get(7)?,
            total_stale_issues: row.get(8)?,
            avg_priority_score: row.get(9)?,
            top_priority_score: row.get(10)?,
        })
    })?;

    let mut points = Vec::new();
    for row in rows {
        points.push(row?);
    }
    points.reverse();

    Ok(Some(ScanTimeline {
        current_scan_id: id.to_string(),
        points,
    }))
}

pub fn previous_scan_for_params(
    current_id: &str,
    current_created_at: &str,
    params: &ScanParams,
) -> Result<Option<ScanRecord>> {
    let conn = connect()?;
    let signature = params_signature(params);
    let previous_id: Option<String> = conn
        .query_row(
            r#"
            SELECT id
            FROM scans
            WHERE params_signature = ?1 AND created_at < ?2 AND id != ?3
            ORDER BY created_at DESC
            LIMIT 1
            "#,
            params![signature, current_created_at, current_id],
            |row| row.get(0),
        )
        .optional()?;

    match previous_id {
        Some(id) => get_scan(&id),
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::params_signature;
    use crate::models::ScanParams;

    #[test]
    fn direct_scan_trends_ignore_discovery_only_fields() {
        let first = ScanParams {
            search_query: "repo:PatchHive/PatchHive".into(),
            topics: vec!["maintenance".into()],
            languages: vec!["rust".into()],
            min_stars: 25,
            max_repos: 8,
            issues_per_repo: 30,
            stale_days: 45,
        };
        let mut second = first.clone();
        second.search_query = "repo:patchhive/patchhive".into();
        second.topics = vec!["unrelated".into()];
        second.languages = vec!["typescript".into()];
        second.min_stars = 9_999;
        second.max_repos = 25;

        assert_eq!(params_signature(&first), params_signature(&second));

        second.stale_days = 90;
        assert_ne!(params_signature(&first), params_signature(&second));
    }
}
