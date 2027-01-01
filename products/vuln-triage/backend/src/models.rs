use serde::{Deserialize, Serialize};

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScanRequest {
    #[serde(default)]
    pub repo: String,
    #[serde(default = "default_true")]
    pub include_code_scanning: bool,
    #[serde(default = "default_true")]
    pub include_dependency_alerts: bool,
}

/// What a score is made of. The points of all parts, kept within 0 and 100, are the score.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScorePart {
    pub factor: ScoreFactor,
    pub points: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScoreFactor {
    Severity,
    Reach,
    TestCode,
    AttackLikelihood,
    FixAvailable,
}

/// Whether a scan read a feed. Scans from before this was saved are `Unknown`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FeedState {
    Read,
    Failed,
    NotAsked,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Feeds {
    #[serde(default)]
    pub code_scanning: FeedState,
    #[serde(default)]
    pub dependency_alerts: FeedState,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct VulnerabilityFinding {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub recommendation: String,
    #[serde(default)]
    pub severity: String,
    #[serde(default)]
    pub score: u32,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub owner_hint: String,
    #[serde(default)]
    pub location: String,
    #[serde(default)]
    pub package_name: String,
    #[serde(default)]
    pub ecosystem: String,
    #[serde(default)]
    pub reachability: String,
    #[serde(default)]
    pub next_action: String,
    #[serde(default)]
    pub tool_name: String,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub identifiers: Vec<String>,
    #[serde(default)]
    pub evidence: Vec<String>,
    #[serde(default)]
    pub references: Vec<String>,
    /// Empty for scans from before the parts were saved.
    #[serde(default)]
    pub score_parts: Vec<ScorePart>,
    /// When GitHub opened the alert. `created_at` is its last change.
    #[serde(default)]
    pub opened_at: String,
    #[serde(default)]
    pub vulnerable_range: String,
    #[serde(default)]
    pub first_patched_version: String,
    /// The EPSS estimate, from 0 to 1, that someone attacks this within 30 days.
    #[serde(default)]
    pub attack_likelihood: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct VulnMetrics {
    #[serde(default)]
    pub code_scanning_alerts: u32,
    #[serde(default)]
    pub dependency_alerts: u32,
    #[serde(default)]
    pub tracked_findings: u32,
    #[serde(default)]
    pub fix_now: u32,
    #[serde(default)]
    pub plan_next: u32,
    #[serde(default)]
    pub watch: u32,
    #[serde(default, alias = "runtime_exposed")]
    pub runtime_scoped: u32,
    #[serde(default)]
    pub owner_scoped: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct VulnScanResult {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub repo: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub metrics: VulnMetrics,
    #[serde(default)]
    pub findings: Vec<VulnerabilityFinding>,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub feeds: Feeds,
}

impl VulnScanResult {
    /// Fills in what an older scan still shows about its feeds. No alerts and no warning can
    /// mean an empty feed or one that was switched off, so that stays unknown.
    pub fn with_known_feeds(mut self) -> Self {
        let older = |state: FeedState, count: u32, warning: &str| match state {
            FeedState::Unknown if self.warnings.iter().any(|text| text.starts_with(warning)) => {
                FeedState::Failed
            }
            FeedState::Unknown if count > 0 => FeedState::Read,
            state => state,
        };
        self.feeds = Feeds {
            code_scanning: older(
                self.feeds.code_scanning,
                self.metrics.code_scanning_alerts,
                "Code scanning alerts could not be read",
            ),
            dependency_alerts: older(
                self.feeds.dependency_alerts,
                self.metrics.dependency_alerts,
                "Dependency alerts could not be read",
            ),
        };
        self
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HistoryItem {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub repo: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub tracked_findings: u32,
    #[serde(default)]
    pub fix_now: u32,
    #[serde(default)]
    pub plan_next: u32,
    #[serde(default)]
    pub watch: u32,
    #[serde(default)]
    pub code_scanning_alerts: u32,
    #[serde(default)]
    pub dependency_alerts: u32,
    #[serde(default, alias = "runtime_exposed")]
    pub runtime_scoped: u32,
    #[serde(default)]
    pub owner_scoped: u32,
    #[serde(default)]
    pub feeds: Feeds,
    #[serde(default)]
    pub created_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OverviewCounts {
    #[serde(default)]
    pub scans: u32,
    #[serde(default)]
    pub repos: u32,
    #[serde(default)]
    pub tracked_findings: u32,
    #[serde(default)]
    pub fix_now: u32,
    #[serde(default)]
    pub plan_next: u32,
    #[serde(default)]
    pub watch: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OverviewPayload {
    #[serde(default)]
    pub product: String,
    #[serde(default)]
    pub tagline: String,
    #[serde(default)]
    pub counts: OverviewCounts,
    #[serde(default)]
    pub recent_scans: Vec<HistoryItem>,
}

#[cfg(test)]
mod tests {
    use super::{FeedState, VulnMetrics, VulnScanResult};

    #[test]
    fn an_older_scan_never_claims_that_it_read_an_empty_feed() {
        let scan: VulnScanResult = serde_json::from_str(
            r#"{"metrics":{"dependency_alerts":2},"warnings":["Code scanning alerts could not be read for a/b: 403"]}"#,
        )
        .expect("an older scan should load");
        let feeds = scan.with_known_feeds().feeds;
        assert_eq!(feeds.code_scanning, FeedState::Failed);
        assert_eq!(feeds.dependency_alerts, FeedState::Read);

        let silent = VulnScanResult::default().with_known_feeds().feeds;
        assert_eq!(silent.code_scanning, FeedState::Unknown);
        assert_eq!(silent.dependency_alerts, FeedState::Unknown);
    }

    #[test]
    fn runtime_scope_reads_legacy_scans_and_uses_the_precise_contract_name() {
        let metrics: VulnMetrics = serde_json::from_str(r#"{"runtime_exposed":44}"#)
            .expect("legacy metrics should deserialize");
        assert_eq!(metrics.runtime_scoped, 44);

        let json = serde_json::to_value(metrics).expect("metrics should serialize");
        assert_eq!(json["runtime_scoped"], 44);
        assert!(json.get("runtime_exposed").is_none());
    }
}
