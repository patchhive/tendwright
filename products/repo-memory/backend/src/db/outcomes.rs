// db/outcomes.rs - One record per lesson per change, with what became of it

use std::collections::BTreeMap;

use patchhive_product_core::lesson_guard::{CheckState, GuardResult, GuardState};
use patchhive_product_core::repo_memory::{ChangeIdentity, ChangeResult};
use rusqlite::{params, Connection, OptionalExtension, Row, TransactionBehavior};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{connect, ensure_column};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeState {
    /// The lesson may apply. Nothing else is known.
    Matched,
    Compliant,
    Intervention,
    Corrected,
    Abandoned,
    Overridden,
    FalsePositive,
    /// The failure came back in a change that the lesson did not match.
    Missed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecidedBy {
    /// Nobody has decided anything yet.
    None,
    Person,
    /// The same file check, on a newer commit.
    Recheck,
    PullRequest,
    /// The lesson's test, and the GitHub check that runs it.
    Check,
    /// A reported failure.
    Report,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FailGuardOutcome {
    pub id: String,
    pub guardrail_id: String,
    pub lesson: String,
    pub repo: String,
    pub change_ref: String,
    pub change_title: String,
    pub revision: String,
    pub state: OutcomeState,
    pub decided_by: DecidedBy,
    pub note: String,
    pub matched_paths: Vec<String>,
    /// Whether the latest known commit still touches the lesson's files.
    pub still_matches: bool,
    /// How the pull request ended. Empty while that is unknown.
    pub change_result: Option<ChangeResult>,
    /// The first commit on which the test failed or was gone. Empty without one, and once
    /// a person has decided.
    #[serde(skip)]
    pub failed_revision: String,
    pub created_at: String,
    pub updated_at: String,
}

/// What one check found out about one guardrail.
pub struct Observation {
    pub guardrail_id: String,
    /// `None` when the lesson does not apply to the change.
    pub matched_paths: Option<Vec<String>>,
}

const COLUMNS: &str = "o.id, o.guardrail_id, COALESCE(g.title, ''), o.repo, o.change_ref,
    o.change_title, o.revision, o.state, o.decided_by, o.note, o.matched_paths_json,
    o.still_matches, o.change_result, o.created_at, o.updated_at, o.failed_revision";
const TABLES: &str =
    "failguard_outcomes o LEFT JOIN failguard_guardrails g ON g.id = o.guardrail_id";

pub(super) fn init_outcomes(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS failguard_outcomes (
          id TEXT PRIMARY KEY,
          guardrail_id TEXT NOT NULL,
          repo TEXT NOT NULL,
          change_ref TEXT NOT NULL,
          change_title TEXT NOT NULL,
          revision TEXT NOT NULL,
          state TEXT NOT NULL,
          decided_by TEXT NOT NULL,
          note TEXT NOT NULL,
          matched_paths_json TEXT NOT NULL,
          still_matches INTEGER NOT NULL,
          change_result TEXT NOT NULL,
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL,
          failed_revision TEXT NOT NULL DEFAULT '',
          UNIQUE (guardrail_id, change_ref)
        );
        CREATE INDEX IF NOT EXISTS idx_failguard_outcomes_repo_updated
          ON failguard_outcomes (repo, updated_at DESC);
        CREATE INDEX IF NOT EXISTS idx_failguard_outcomes_change
          ON failguard_outcomes (change_ref);
        "#,
    )?;
    ensure_column(
        conn,
        "failguard_outcomes",
        "failed_revision",
        "TEXT NOT NULL DEFAULT ''",
    )
}

impl FailGuardOutcome {
    fn new(guardrail_id: &str, repo: &str, change: &ChangeIdentity, state: OutcomeState) -> Self {
        let now = chrono::Utc::now().to_rfc3339();
        Self {
            id: Uuid::new_v4().to_string(),
            guardrail_id: guardrail_id.into(),
            lesson: String::new(),
            repo: repo.into(),
            change_ref: change.change_ref.clone(),
            change_title: change.title.clone(),
            revision: change.revision.clone(),
            state,
            decided_by: DecidedBy::None,
            note: String::new(),
            matched_paths: Vec::new(),
            still_matches: true,
            change_result: None,
            failed_revision: String::new(),
            created_at: now.clone(),
            updated_at: now,
        }
    }

    fn decide(&mut self, state: OutcomeState, decided_by: DecidedBy, note: &str) {
        self.state = state;
        self.decided_by = decided_by;
        self.note = note.into();
    }

    /// An intervention ends when a newer commit no longer touches the lesson's files, or
    /// when the pull request is closed without merging.
    fn settle(&mut self) {
        if self.state != OutcomeState::Intervention {
            return;
        }
        let note = self.note.clone();
        if !self.still_matches {
            self.decide(OutcomeState::Corrected, DecidedBy::Recheck, &note);
        } else if self.change_result == Some(ChangeResult::ClosedUnmerged) {
            self.decide(OutcomeState::Abandoned, DecidedBy::PullRequest, &note);
        }
    }

    fn observe(&mut self, change: &ChangeIdentity, matched_paths: Option<&[String]>) {
        if self.state == OutcomeState::Missed {
            return;
        }
        let newer_commit = !self.revision.is_empty()
            && !change.revision.is_empty()
            && self.revision != change.revision;
        if !change.title.is_empty() {
            self.change_title = change.title.clone();
        }
        let Some(matched_paths) = matched_paths else {
            // On the same commit this is a difference between two callers, not a correction.
            if newer_commit {
                self.revision = change.revision.clone();
                self.still_matches = false;
                self.settle();
            }
            return;
        };
        self.matched_paths = matched_paths.to_vec();
        if !change.revision.is_empty() {
            self.revision = change.revision.clone();
        }
        if !newer_commit {
            return;
        }
        self.still_matches = true;
        // Nobody has looked at the new commit.
        match (self.state, self.decided_by) {
            (OutcomeState::Corrected, DecidedBy::Recheck) => {
                let note = self.note.clone();
                self.decide(OutcomeState::Intervention, DecidedBy::Recheck, &note);
                self.settle();
            }
            (OutcomeState::Intervention, DecidedBy::Check) => self.reopen("intervention"),
            (OutcomeState::Compliant, _) => self.reopen("compliant"),
            (OutcomeState::Corrected, _) => self.reopen("corrected"),
            _ => {}
        }
    }

    fn reopen(&mut self, was: &str) {
        let note = format!("Was {was} until new commits arrived. {}", self.note);
        self.decide(OutcomeState::Matched, DecidedBy::None, note.trim());
    }

    /// Decides from the lesson's test. It never replaces what a person decided, and a commit
    /// without a clear answer keeps what is known about it.
    fn judge(&mut self, result: &GuardResult) {
        let from_test = !self.failed_revision.is_empty();
        let may_decide = match self.decided_by {
            DecidedBy::None | DecidedBy::Check => true,
            DecidedBy::Recheck | DecidedBy::PullRequest => from_test,
            DecidedBy::Person | DecidedBy::Report => false,
        };
        if !may_decide {
            return;
        }
        let (state, note) = match (result.guard, result.check) {
            (GuardState::Removed, _) => (
                OutcomeState::Intervention,
                "The change removes the lesson's test.",
            ),
            (GuardState::Kept, CheckState::Failed) => (
                OutcomeState::Intervention,
                "The check that runs the lesson's test failed. Another test may be the cause.",
            ),
            (GuardState::Kept, CheckState::Passed) => {
                // The same commit failing and then passing is a flaky check, not a fix.
                if self.failed_revision == self.revision {
                    self.failed_revision.clear();
                }
                let note = "The lesson's test is there and its check passed.";
                if self.failed_revision.is_empty() {
                    (OutcomeState::Compliant, note)
                } else {
                    (OutcomeState::Corrected, note)
                }
            }
            _ => return,
        };
        if state == OutcomeState::Intervention && !from_test {
            self.failed_revision = self.revision.clone();
        }
        self.decide(state, DecidedBy::Check, note);
        self.settle();
    }

    fn end(&mut self, result: ChangeResult) {
        self.change_result = (result != ChangeResult::Reopened).then_some(result);
        if (self.state, self.decided_by) == (OutcomeState::Abandoned, DecidedBy::PullRequest) {
            let note = self.note.clone();
            self.decide(OutcomeState::Intervention, DecidedBy::PullRequest, &note);
        }
        self.settle();
    }
}

/// Saves what one check of a change found, for every guardrail that was looked at.
pub fn observe_change(
    repo: &str,
    change: &ChangeIdentity,
    observations: &[Observation],
) -> rusqlite::Result<()> {
    let mut conn = connect()?;
    // TrustGate and MergeKeeper may check the same change at the same moment.
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    for observation in observations {
        let paths = observation.matched_paths.as_deref();
        let known = find(&tx, &observation.guardrail_id, &change.change_ref)?;
        let mut outcome = match (known, paths) {
            (Some(known), _) => known,
            (None, Some(_)) => FailGuardOutcome::new(
                &observation.guardrail_id,
                repo,
                change,
                OutcomeState::Matched,
            ),
            (None, None) => continue,
        };
        outcome.observe(change, paths);
        save(&tx, &mut outcome)?;
    }
    tx.commit()
}

/// Applies what a commit did to the tests of its lessons. Returns how many records it was
/// for. A report about a commit that is no longer the latest one is left out.
pub fn judge_change(
    repo: &str,
    change: &ChangeIdentity,
    results: &[GuardResult],
) -> rusqlite::Result<usize> {
    let mut conn = connect()?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut judged = 0;
    for result in results {
        let known = find(&tx, &result.guardrail_id, &change.change_ref)?;
        let Some(mut outcome) =
            known.filter(|known| known.repo == repo && known.revision == change.revision)
        else {
            continue;
        };
        outcome.judge(result);
        save(&tx, &mut outcome)?;
        judged += 1;
    }
    tx.commit()?;
    Ok(judged)
}

/// Records a failure that came back without the lesson matching. A change that already has
/// a record was matched, so it was not missed.
pub fn record_miss(
    guardrail_id: &str,
    repo: &str,
    change: &ChangeIdentity,
) -> rusqlite::Result<()> {
    let mut conn = connect()?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if find(&tx, guardrail_id, &change.change_ref)?.is_none() {
        let mut outcome = FailGuardOutcome::new(guardrail_id, repo, change, OutcomeState::Missed);
        outcome.decided_by = DecidedBy::Report;
        outcome.still_matches = false;
        save(&tx, &mut outcome)?;
    }
    tx.commit()
}

/// Returns how many records the change has.
pub fn end_change(repo: &str, change_ref: &str, result: ChangeResult) -> rusqlite::Result<usize> {
    let mut conn = connect()?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut outcomes = tx
        .prepare(&format!(
            "SELECT {COLUMNS} FROM {TABLES} WHERE o.repo = ?1 AND o.change_ref = ?2"
        ))?
        .query_map(params![repo, change_ref], decode)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for outcome in &mut outcomes {
        outcome.end(result);
        save(&tx, outcome)?;
    }
    tx.commit()?;
    Ok(outcomes.len())
}

/// A person's decision. `None` when there is no such record.
pub fn decide_outcome(
    id: &str,
    state: OutcomeState,
    note: &str,
) -> rusqlite::Result<Option<FailGuardOutcome>> {
    let mut conn = connect()?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let Some(mut outcome) = get(&tx, id)? else {
        return Ok(None);
    };
    if outcome.state == OutcomeState::Missed {
        return Ok(Some(outcome));
    }
    let decided_by = if state == OutcomeState::Matched {
        DecidedBy::None
    } else {
        DecidedBy::Person
    };
    outcome.decide(state, decided_by, note);
    outcome.failed_revision.clear();
    outcome.settle();
    save(&tx, &mut outcome)?;
    tx.commit()?;
    Ok(Some(outcome))
}

pub fn failguard_outcome(id: &str) -> rusqlite::Result<Option<FailGuardOutcome>> {
    get(&*connect()?, id)
}

pub fn list_failguard_outcomes(
    repo: Option<&str>,
    guardrail_id: Option<&str>,
    limit: u32,
) -> rusqlite::Result<Vec<FailGuardOutcome>> {
    let conn = connect()?;
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM {TABLES}
         WHERE (?1 IS NULL OR o.repo = ?1) AND (?2 IS NULL OR o.guardrail_id = ?2)
         ORDER BY o.updated_at DESC, o.id LIMIT ?3"
    ))?;
    let rows = stmt.query_map(params![repo, guardrail_id, limit], decode)?;
    rows.collect()
}

pub type OutcomeCounts = BTreeMap<OutcomeState, u32>;

/// How many changes are in each state, for each guardrail.
pub fn count_failguard_outcomes(
    repo: Option<&str>,
) -> rusqlite::Result<BTreeMap<String, OutcomeCounts>> {
    let conn = connect()?;
    let mut stmt = conn.prepare(
        "SELECT guardrail_id, state, COUNT(*) FROM failguard_outcomes
         WHERE ?1 IS NULL OR repo = ?1 GROUP BY guardrail_id, state",
    )?;
    let mut rows = stmt.query(params![repo])?;
    let mut counts = BTreeMap::<String, OutcomeCounts>::new();
    while let Some(row) = rows.next()? {
        counts
            .entry(row.get(0)?)
            .or_default()
            .insert(word(row, 1)?, row.get(2)?);
    }
    Ok(counts)
}

fn get(conn: &Connection, id: &str) -> rusqlite::Result<Option<FailGuardOutcome>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM {TABLES} WHERE o.id = ?1"),
        params![id],
        decode,
    )
    .optional()
}

fn find(
    conn: &Connection,
    guardrail_id: &str,
    change_ref: &str,
) -> rusqlite::Result<Option<FailGuardOutcome>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM {TABLES} WHERE o.guardrail_id = ?1 AND o.change_ref = ?2"),
        params![guardrail_id, change_ref],
        decode,
    )
    .optional()
}

fn save(conn: &Connection, outcome: &mut FailGuardOutcome) -> rusqlite::Result<()> {
    outcome.updated_at = chrono::Utc::now().to_rfc3339();
    conn.execute(
        r#"
        INSERT OR REPLACE INTO failguard_outcomes (
          id, guardrail_id, repo, change_ref, change_title, revision, state, decided_by, note,
          matched_paths_json, still_matches, change_result, created_at, updated_at,
          failed_revision
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
        "#,
        params![
            outcome.id,
            outcome.guardrail_id,
            outcome.repo,
            outcome.change_ref,
            outcome.change_title,
            outcome.revision,
            to_word(&outcome.state),
            to_word(&outcome.decided_by),
            outcome.note,
            serde_json::to_string(&outcome.matched_paths).unwrap_or_else(|_| "[]".into()),
            outcome.still_matches,
            outcome
                .change_result
                .as_ref()
                .map(to_word)
                .unwrap_or_default(),
            outcome.created_at,
            outcome.updated_at,
            outcome.failed_revision,
        ],
    )?;
    Ok(())
}

fn decode(row: &Row<'_>) -> rusqlite::Result<FailGuardOutcome> {
    let result: String = row.get(12)?;
    Ok(FailGuardOutcome {
        id: row.get(0)?,
        guardrail_id: row.get(1)?,
        lesson: row.get(2)?,
        repo: row.get(3)?,
        change_ref: row.get(4)?,
        change_title: row.get(5)?,
        revision: row.get(6)?,
        state: word(row, 7)?,
        decided_by: word(row, 8)?,
        note: row.get(9)?,
        matched_paths: serde_json::from_str(&row.get::<_, String>(10)?).unwrap_or_default(),
        still_matches: row.get(11)?,
        change_result: if result.is_empty() {
            None
        } else {
            Some(word(row, 12)?)
        },
        created_at: row.get(13)?,
        updated_at: row.get(14)?,
        failed_revision: row.get(15)?,
    })
}

/// The word that the API uses for a value.
fn to_word<T: Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(word)) => word,
        _ => String::new(),
    }
}

fn word<T: serde::de::DeserializeOwned>(row: &Row<'_>, column: usize) -> rusqlite::Result<T> {
    serde_json::from_value(row.get::<_, String>(column)?.into()).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            rusqlite::types::Type::Text,
            Box::new(error),
        )
    })
}
