// scoring.rs - Scoring, severity, reachability, and ranking functions for VulnTriage

use crate::models::{ScoreFactor, ScorePart};

pub fn code_scanning_severity(alert: &crate::github::GitHubCodeScanningAlert) -> String {
    if !alert.rule.security_severity_level.trim().is_empty() {
        alert
            .rule
            .security_severity_level
            .trim()
            .to_ascii_lowercase()
    } else if !alert.rule.severity.trim().is_empty() {
        normalize_severity(alert.rule.severity.trim())
    } else {
        "medium".into()
    }
}

pub fn dependabot_severity(alert: &crate::github::GitHubDependabotAlert) -> &str {
    let vuln = alert.security_vulnerability.severity.trim();
    if !vuln.is_empty() {
        vuln
    } else if !alert.security_advisory.severity.trim().is_empty() {
        alert.security_advisory.severity.trim()
    } else {
        "medium"
    }
}

pub fn normalize_severity(value: &str) -> String {
    match value.to_ascii_lowercase().as_str() {
        "error" => "high".into(),
        "warning" => "medium".into(),
        "note" => "low".into(),
        other => other.into(),
    }
}

pub fn code_scanning_reachability(path: &str, classifications: &[String]) -> &'static str {
    // The leading slash lets `/api/` match a folder at the root too.
    let lower = format!("/{}", path.to_ascii_lowercase());
    if classifications
        .iter()
        .any(|value| value.to_ascii_lowercase().contains("test"))
        || lower.contains("/test/")
        || lower.contains("/tests/")
        || lower.contains("/spec/")
    {
        return "test-only";
    }
    if lower.starts_with("/.github/workflows/") || lower.contains("/ci/") {
        return "ci-only";
    }
    if lower.contains("/routes/")
        || lower.contains("/controller")
        || lower.contains("/api/")
        || lower.contains("/server/")
        || lower.contains("/handlers/")
    {
        return "public surface";
    }
    if lower.contains("/src/")
        || lower.contains("/app/")
        || lower.contains("/lib/")
        || lower.contains("/backend/")
    {
        return "runtime path";
    }
    "unknown"
}

pub fn dependency_reachability(manifest_path: &str, scope: &str) -> &'static str {
    let scope = scope.trim().to_ascii_lowercase();
    let lower = manifest_path.to_ascii_lowercase();
    if scope == "runtime" {
        return "runtime dependency";
    }
    if lower.starts_with(".github/") || lower.contains("actions") {
        return "ci-only";
    }
    if scope == "development" || lower.contains("requirements-dev") || lower.contains("test") {
        return "tooling";
    }
    "unknown"
}

fn part(factor: ScoreFactor, points: i32) -> ScorePart {
    ScorePart { factor, points }
}

pub fn total(parts: &[ScorePart]) -> u32 {
    let sum: i32 = parts.iter().map(|part| part.points).sum();
    sum.clamp(0, 100) as u32
}

pub fn code_scanning_score(
    severity: &str,
    reachability: &str,
    classifications: &[String],
) -> Vec<ScorePart> {
    let reach = match reachability {
        "public surface" => 20,
        "runtime path" => 12,
        "ci-only" => 4,
        "test-only" => 1,
        _ => 6,
    };
    let mut parts = vec![
        part(ScoreFactor::Severity, severity_score(severity)),
        part(ScoreFactor::Reach, reach),
    ];
    if classifications
        .iter()
        .any(|value| value.to_ascii_lowercase().contains("test"))
    {
        parts.push(part(ScoreFactor::TestCode, -18));
    }
    parts
}

pub fn dependency_alert_score(
    alert: &crate::github::GitHubDependabotAlert,
    severity: &str,
    reachability: &str,
) -> Vec<ScorePart> {
    let reach = match reachability {
        "runtime dependency" => 18,
        "tooling" => 4,
        "ci-only" => 3,
        _ => 8,
    };
    let mut parts = vec![
        part(ScoreFactor::Severity, severity_score(severity)),
        part(ScoreFactor::Reach, reach),
    ];
    if let Some(epss) = alert.security_advisory.epss.as_ref() {
        let points = if epss.percentage >= 0.5 {
            18
        } else if epss.percentage >= 0.1 {
            10
        } else if epss.percentage >= 0.01 {
            5
        } else {
            0
        };
        parts.push(part(ScoreFactor::AttackLikelihood, points));
    }
    if !first_patched_version(alert).is_empty() {
        parts.push(part(ScoreFactor::FixAvailable, 4));
    }
    parts
}

pub fn first_patched_version(alert: &crate::github::GitHubDependabotAlert) -> &str {
    alert
        .security_vulnerability
        .first_patched_version
        .as_ref()
        .map_or("", |version| version.identifier.trim())
}

pub fn severity_score(severity: &str) -> i32 {
    match severity.to_ascii_lowercase().as_str() {
        "critical" => 72,
        "high" => 56,
        "medium" | "moderate" => 38,
        "low" => 20,
        "warning" => 18,
        "note" => 8,
        _ => 28,
    }
}

pub fn recommend(score: u32, severity: &str) -> String {
    if severity == "critical" || score >= 70 {
        "fix_now".into()
    } else if score >= 42 {
        "plan_next".into()
    } else {
        "watch".into()
    }
}

pub fn recommendation_rank(value: &str) -> u8 {
    match value {
        "fix_now" => 3,
        "plan_next" => 2,
        _ => 1,
    }
}

pub fn severity_rank(value: &str) -> u8 {
    match value {
        "critical" => 5,
        "high" => 4,
        "medium" | "moderate" => 3,
        "low" => 2,
        "warning" => 2,
        "note" => 1,
        _ => 1,
    }
}

pub fn owner_hint_for_path(path: &str) -> &'static str {
    let lower = path.to_ascii_lowercase();
    if lower.starts_with(".github/")
        || lower.starts_with("ci/")
        || lower.contains("/workflows/")
        || lower.contains("/ci/")
    {
        "platform / CI owners"
    } else if lower.starts_with("frontend/")
        || lower.starts_with("web/")
        || lower.starts_with("ui/")
        || lower.contains("/frontend/")
        || lower.contains("/web/")
        || lower.contains("/ui/")
    {
        "frontend owners"
    } else if lower.starts_with("mobile/")
        || lower.starts_with("android/")
        || lower.starts_with("ios/")
        || lower.contains("/mobile/")
        || lower.contains("/android/")
        || lower.contains("/ios/")
    {
        "mobile owners"
    } else if lower.starts_with("infra/")
        || lower.starts_with("terraform/")
        || lower.starts_with("helm/")
        || lower.starts_with("k8s/")
        || lower.contains("/infra/")
        || lower.contains("/terraform/")
        || lower.contains("/helm/")
        || lower.contains("/k8s/")
    {
        "infrastructure owners"
    } else if lower.starts_with("backend/")
        || lower.starts_with("server/")
        || lower.starts_with("api/")
        || lower.starts_with("routes/")
        || lower.contains("/backend/")
        || lower.contains("/server/")
        || lower.contains("/api/")
        || lower.contains("/routes/")
    {
        "backend owners"
    } else if lower.starts_with("auth/")
        || lower.starts_with("security/")
        || lower.contains("/auth/")
        || lower.contains("/security/")
    {
        "auth / security owners"
    } else if lower.starts_with("test/")
        || lower.starts_with("tests/")
        || lower.starts_with("spec/")
        || lower.contains("/test/")
        || lower.contains("/tests/")
        || lower.contains("/spec/")
    {
        "quality owners"
    } else {
        "repo maintainers"
    }
}
