use patchhive_product_core::contract::{
    cadence_from_hours, interval_cron_label, DispatchActionInput, ScheduleExecutionState,
    SuiteScheduleRecord, TargetSelectionMode,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;

pub use patchhive_github_data::models::{GitHubIssue, GitHubRepository as SearchRepo};

pub fn consolidate_scan_warnings(warnings: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    warnings
        .iter()
        .filter_map(|warning| {
            let normalized = warning.trim().to_ascii_lowercase();
            let key = if normalized.contains("todo/fixme code search")
                && normalized.contains("rest of the queue")
            {
                "marker-scan-scope-limit".to_string()
            } else {
                normalized
            };

            seen.insert(key).then(|| warning.clone())
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanParams {
    pub search_query: String,
    pub topics: Vec<String>,
    pub languages: Vec<String>,
    pub min_stars: u32,
    pub max_repos: u32,
    pub issues_per_repo: u32,
    pub stale_days: u32,
}

impl Default for ScanParams {
    fn default() -> Self {
        Self {
            search_query: String::new(),
            topics: Vec::new(),
            languages: vec!["rust".into()],
            min_stars: 25,
            max_repos: 8,
            issues_per_repo: 30,
            stale_days: 45,
        }
    }
}

impl ScanParams {
    pub fn direct_repository(&self) -> Option<String> {
        self.search_query
            .trim()
            .strip_prefix("repo:")
            .and_then(patchhive_product_core::scope_policy::normalize_repo_name)
    }

    pub fn target_selection_mode(&self) -> TargetSelectionMode {
        if self.search_query.trim().starts_with("repo:") {
            TargetSelectionMode::Direct
        } else {
            TargetSelectionMode::Discovery
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IssueSample {
    pub number: u32,
    pub title: String,
    pub url: String,
    pub updated_at: String,
    pub age_days: i64,
    pub comments: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateCandidate {
    pub left_number: u32,
    pub right_number: u32,
    pub left_title: String,
    pub right_title: String,
    pub similarity: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoreFactor {
    pub key: String,
    pub label: String,
    pub impact: f64,
    /// The most this factor can add. Missing in a scan that was scored before the parts of
    /// the score added up to 100.
    #[serde(default)]
    pub max: f64,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecurringBugCluster {
    pub label: String,
    pub issue_count: u32,
    pub shared_terms: Vec<String>,
    pub examples: Vec<IssueSample>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepoSignal {
    pub full_name: String,
    pub repo_url: String,
    pub description: String,
    pub language: String,
    pub stars: u32,
    pub open_issues: u32,
    pub sampled_issues: u32,
    pub stale_issues: u32,
    pub unlabeled_issues: u32,
    pub stale_bug_issues: u32,
    pub stale_high_comment_issues: u32,
    pub duplicate_candidates: Vec<DuplicateCandidate>,
    pub recurring_bug_clusters: Vec<RecurringBugCluster>,
    pub todo_count: u32,
    pub fixme_count: u32,
    #[serde(default = "default_true")]
    pub todo_available: bool,
    #[serde(default = "default_true")]
    pub fixme_available: bool,
    pub priority_score: f64,
    pub score_breakdown: Vec<ScoreFactor>,
    pub summary: String,
    pub signals: Vec<String>,
    pub issue_examples: Vec<IssueSample>,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub trend: Option<RepoSignalTrend>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepoListItem {
    pub repo: String,
    pub list_type: String,
    pub added_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanSummary {
    pub total_repos: u32,
    pub total_signals: u32,
    pub top_repo: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepoSignalTrend {
    pub status: String,
    pub compared_to_scan_id: String,
    pub compared_to_created_at: String,
    pub previous_priority_score: f64,
    pub priority_delta: f64,
    pub stale_delta: i32,
    pub duplicate_delta: i32,
    pub marker_delta: i32,
    pub recurring_delta: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanTrendSummary {
    pub compared_to_scan_id: String,
    pub compared_to_created_at: String,
    pub total_repos_delta: i32,
    pub total_signals_delta: i32,
    pub new_repos: u32,
    pub dropped_repos: u32,
    pub rising_repos: u32,
    pub improving_repos: u32,
    pub steady_repos: u32,
    #[serde(default)]
    pub comparable_repos: u32,
    #[serde(default)]
    pub cohort_comparable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanRecord {
    pub id: String,
    pub created_at: String,
    pub params: ScanParams,
    pub target_selection_mode: TargetSelectionMode,
    pub summary: ScanSummary,
    pub repos: Vec<RepoSignal>,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub trigger_type: String,
    #[serde(default)]
    pub schedule_name: Option<String>,
    #[serde(default)]
    pub trend: Option<ScanTrendSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanHistoryItem {
    pub id: String,
    pub created_at: String,
    pub search_query: String,
    pub target_selection_mode: TargetSelectionMode,
    pub topics: Vec<String>,
    pub languages: Vec<String>,
    pub max_repos: u32,
    pub total_repos: u32,
    pub total_signals: u32,
    pub top_repo: String,
    #[serde(default)]
    pub warning_count: u32,
    #[serde(default)]
    pub trigger_type: String,
    #[serde(default)]
    pub schedule_name: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OverviewCounts {
    pub scans: u32,
    pub repositories: u32,
    pub signals: u32,
    pub warnings: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OverviewPayload {
    pub product: String,
    pub tagline: String,
    pub counts: OverviewCounts,
    pub recent_scans: Vec<ScanHistoryItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanPreset {
    pub name: String,
    pub params: ScanParams,
    pub target_selection_mode: TargetSelectionMode,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanSchedule {
    pub name: String,
    pub params: ScanParams,
    pub target_selection_mode: TargetSelectionMode,
    pub cadence_hours: u32,
    pub enabled: bool,
    pub created_at: String,
    pub updated_at: String,
    pub next_run_at: String,
    pub last_execution: ScheduleExecutionState,
}

impl ScanSchedule {
    pub fn to_suite_schedule_record(&self) -> SuiteScheduleRecord {
        let mut target_scope = serde_json::to_value(&self.params).unwrap_or(Value::Null);
        if let Value::Object(fields) = &mut target_scope {
            fields.insert(
                "target_selection_mode".into(),
                serde_json::to_value(self.target_selection_mode).unwrap_or(Value::Null),
            );
        }
        let mut dispatch = DispatchActionInput {
            payload: target_scope.clone(),
            ..DispatchActionInput::default()
        };
        dispatch
            .path_params
            .insert("name".into(), self.name.clone());

        let mut record = SuiteScheduleRecord::new(
            format!("signal-hive:{}", self.name),
            self.name.clone(),
            "signal-hive",
            "scan",
        );
        record.cadence = cadence_from_hours(self.cadence_hours);
        record.cron = interval_cron_label(self.cadence_hours);
        record.timezone = "UTC".into();
        record.enabled = self.enabled;
        record.target_scope = target_scope;
        record.approval_policy = "read_only_auto".into();
        record.next_run_at = self.next_run_at.clone();
        record.last_execution = self.last_execution.clone();
        record.dispatch = dispatch;
        record
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanReport {
    pub filename: String,
    pub markdown: String,
    pub exported_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanTimelinePoint {
    pub id: String,
    pub created_at: String,
    pub total_repos: u32,
    pub total_signals: u32,
    pub total_stale_issues: u32,
    pub avg_priority_score: f64,
    pub top_priority_score: f64,
    pub top_repo: String,
    pub target_selection_mode: TargetSelectionMode,
    pub trigger_type: String,
    pub schedule_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanTimeline {
    pub current_scan_id: String,
    pub points: Vec<ScanTimelinePoint>,
}

fn default_true() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::{consolidate_scan_warnings, ScanParams, ScanSchedule};
    use patchhive_product_core::contract::{ScheduleExecutionState, TargetSelectionMode};

    #[test]
    fn suite_schedule_records_preserve_direct_target_mode() {
        let params = ScanParams {
            search_query: "repo:patchhive/patchhive".into(),
            ..ScanParams::default()
        };
        let schedule = ScanSchedule {
            name: "direct-daily".into(),
            target_selection_mode: params.target_selection_mode(),
            params,
            cadence_hours: 24,
            enabled: true,
            created_at: "2026-07-15T00:00:00Z".into(),
            updated_at: "2026-07-15T00:00:00Z".into(),
            next_run_at: "2026-07-16T00:00:00Z".into(),
            last_execution: ScheduleExecutionState::NeverRun,
        };

        assert_eq!(schedule.target_selection_mode, TargetSelectionMode::Direct);
        let suite_record = schedule.to_suite_schedule_record();
        assert_eq!(suite_record.target_scope["target_selection_mode"], "direct");
        assert_eq!(
            suite_record.dispatch.payload["search_query"],
            "repo:patchhive/patchhive"
        );
    }

    #[test]
    fn equivalent_marker_scope_warnings_are_presented_once() {
        let warnings = vec![
            "SignalHive only ran TODO/FIXME code search on the top 4 repos in this scan to stay within GitHub search limits. Marker counts are unavailable for the rest of the queue.".into(),
            "SignalHive capped TODO/FIXME code search to the highest-priority repos in this scan, so the rest of the queue does not include marker counts.".into(),
            "GitHub code search rate-limited TODO/FIXME scanning for `owner/repo`. Marker counts may be partial or unavailable in this scan.".into(),
        ];

        let consolidated = consolidate_scan_warnings(&warnings);
        assert_eq!(consolidated.len(), 2);
        assert_eq!(consolidated[0], warnings[0]);
        assert_eq!(consolidated[1], warnings[2]);
    }
}
