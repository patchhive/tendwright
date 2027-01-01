// analysis.rs - Core scan logic and finding mapping for VulnTriage

use chrono::Utc;
use uuid::Uuid;

use crate::{
    github,
    models::{FeedState, Feeds, VulnMetrics, VulnScanResult, VulnerabilityFinding},
    state::AppState,
};

use super::{
    scoring::{
        code_scanning_reachability, code_scanning_score, code_scanning_severity,
        dependabot_severity, dependency_alert_score, dependency_reachability,
        first_patched_version, owner_hint_for_path, recommend, recommendation_rank, severity_rank,
        total,
    },
    utils::{location_label, push_evidence},
};

const SECURITY_SCOPE_HINT: &str = "Fine-grained PAT: select this repository and grant Metadata read, Code scanning alerts read, Dependabot alerts read; the token owner must have security-alert access. Classic PAT: security_events, or public_repo for public-only scans.";

pub async fn build_scan_result(
    state: &AppState,
    repo: &str,
    include_code_scanning: bool,
    include_dependency_alerts: bool,
) -> Result<VulnScanResult, String> {
    let mut warnings = Vec::new();
    let mut findings = Vec::new();
    let mut feeds = Feeds {
        code_scanning: FeedState::NotAsked,
        dependency_alerts: FeedState::NotAsked,
    };

    if include_code_scanning {
        match github::fetch_code_scanning_alerts(&state.http, repo, u32::MAX).await {
            Ok(alerts) => {
                feeds.code_scanning = FeedState::Read;
                findings.extend(alerts.into_iter().map(code_scanning_to_finding));
            }
            Err(err) => {
                feeds.code_scanning = FeedState::Failed;
                warnings.push(format!(
                    "Code scanning alerts could not be read for {repo}: {err}"
                ));
            }
        }
    }

    if include_dependency_alerts {
        match github::fetch_dependabot_alerts(&state.http, repo, u32::MAX).await {
            Ok(alerts) => {
                feeds.dependency_alerts = FeedState::Read;
                findings.extend(alerts.into_iter().map(dependabot_to_finding));
            }
            Err(err) => {
                feeds.dependency_alerts = FeedState::Failed;
                warnings.push(format!(
                    "Dependency alerts could not be read for {repo}: {err}"
                ));
            }
        }
    }

    findings.sort_by(|left, right| {
        recommendation_rank(&right.recommendation)
            .cmp(&recommendation_rank(&left.recommendation))
            .then_with(|| right.score.cmp(&left.score))
            .then_with(|| severity_rank(&right.severity).cmp(&severity_rank(&left.severity)))
            .then_with(|| left.title.cmp(&right.title))
    });

    let metrics = build_metrics(&findings);
    let summary = build_summary(repo, &metrics, &warnings, feeds, findings.first());

    Ok(VulnScanResult {
        id: Uuid::new_v4().to_string(),
        created_at: Utc::now().to_rfc3339(),
        repo: repo.to_string(),
        summary,
        metrics,
        findings,
        warnings,
        feeds,
    })
}

fn build_metrics(findings: &[VulnerabilityFinding]) -> VulnMetrics {
    let mut metrics = VulnMetrics {
        code_scanning_alerts: findings
            .iter()
            .filter(|item| item.source == "code_scanning")
            .count() as u32,
        dependency_alerts: findings
            .iter()
            .filter(|item| item.source == "dependency_alert")
            .count() as u32,
        tracked_findings: findings.len() as u32,
        ..VulnMetrics::default()
    };

    for finding in findings {
        match finding.recommendation.as_str() {
            "fix_now" => metrics.fix_now += 1,
            "plan_next" => metrics.plan_next += 1,
            _ => metrics.watch += 1,
        }
        if matches!(
            finding.reachability.as_str(),
            "public surface" | "runtime path" | "runtime dependency"
        ) {
            metrics.runtime_scoped += 1;
        }
        if finding.owner_hint != "repo maintainers" {
            metrics.owner_scoped += 1;
        }
    }

    metrics
}

fn build_summary(
    repo: &str,
    metrics: &VulnMetrics,
    warnings: &[String],
    feeds: Feeds,
    top: Option<&VulnerabilityFinding>,
) -> String {
    if metrics.tracked_findings == 0 {
        let token_missing = warnings
            .iter()
            .any(|warning| security_token_missing(warning));
        let token_invalid = warnings
            .iter()
            .any(|warning| security_token_invalid(warning));
        let feature_disabled = warnings
            .iter()
            .any(|warning| security_feature_disabled(warning));
        let permission_blocked = warnings
            .iter()
            .any(|warning| security_permission_blocked(warning));

        if token_missing {
            return format!(
                "VulnTriage could not read GitHub security alerts for `{repo}` because security-feed token access is not configured."
            );
        }
        if token_invalid {
            return format!(
                "VulnTriage could not read GitHub security alerts for `{repo}` because the configured token was rejected by GitHub. Check the token value, then rerun the scan."
            );
        }
        if permission_blocked && feature_disabled {
            return format!(
                "VulnTriage could not fully read GitHub security alerts for `{repo}` because one feed needs token access and another feed is disabled for this repository. Grant the missing security-feed permission ({SECURITY_SCOPE_HINT}) and enable the disabled feed, then rerun the scan."
            );
        }
        if feature_disabled {
            return format!(
                "VulnTriage could not read one or more GitHub security feeds for `{repo}` because the feature is disabled for this repository. Enable code scanning or Dependabot alerts, or use a future public vulnerability fallback."
            );
        }
        if permission_blocked {
            return format!(
                "VulnTriage could not read GitHub security alerts for `{repo}` with the current token. Grant security-feed access ({SECURITY_SCOPE_HINT}), then rerun the scan."
            );
        }
        if !warnings.is_empty() {
            return format!(
                "VulnTriage did not receive actionable findings from the readable feeds for `{repo}`, but one or more GitHub security feeds could not be read."
            );
        }
        for (state, skipped, read) in [
            (feeds.code_scanning, "code scanning", "dependency"),
            (feeds.dependency_alerts, "dependency", "code scanning"),
        ] {
            if state == FeedState::NotAsked {
                return format!(
                    "VulnTriage did not find open {read} alerts in `{repo}`. This scan did not read {skipped} alerts."
                );
            }
        }
        return format!(
            "VulnTriage did not find open security alerts worth ranking in `{repo}` right now."
        );
    }

    let mut summary = format!(
        "VulnTriage ranked {} finding{} for `{repo}`: {} fix now, {} plan next, {} watch.",
        metrics.tracked_findings,
        if metrics.tracked_findings == 1 {
            ""
        } else {
            "s"
        },
        metrics.fix_now,
        metrics.plan_next,
        metrics.watch,
    );
    if let Some(top) = top {
        summary.push_str(&format!(" Highest urgency: {}.", top.title));
    }
    summary
}

fn security_permission_blocked(warning: &str) -> bool {
    crate::github::github_error_is_permission_blocked(warning)
}

fn security_feature_disabled(warning: &str) -> bool {
    crate::github::github_error_is_feature_disabled(warning)
}

fn security_token_missing(warning: &str) -> bool {
    crate::github::github_error_is_token_missing(warning)
}

fn security_token_invalid(warning: &str) -> bool {
    crate::github::github_error_is_token_invalid(warning)
}

fn code_scanning_to_finding(alert: github::GitHubCodeScanningAlert) -> VulnerabilityFinding {
    let location = location_label(
        &alert.most_recent_instance.location.path,
        alert.most_recent_instance.location.start_line,
    );
    let severity = code_scanning_severity(&alert);
    let reachability = code_scanning_reachability(
        &alert.most_recent_instance.location.path,
        &alert.most_recent_instance.classifications,
    );
    let owner_hint = owner_hint_for_path(&alert.most_recent_instance.location.path);
    let score_parts = code_scanning_score(
        &severity,
        reachability,
        &alert.most_recent_instance.classifications,
    );
    let score = total(&score_parts);
    let recommendation = recommend(score, &severity);
    let title = if !alert.rule.name.trim().is_empty() {
        alert.rule.name.clone()
    } else if !alert.rule.id.trim().is_empty() {
        alert.rule.id.clone()
    } else {
        format!("Code scanning alert #{}", alert.number)
    };

    let mut identifiers = vec![format!("alert:{}", alert.number)];
    if !alert.rule.id.trim().is_empty() {
        identifiers.push(alert.rule.id.clone());
    }
    identifiers.extend(
        alert
            .rule
            .tags
            .iter()
            .filter(|tag| tag.contains("cwe"))
            .cloned(),
    );

    let mut evidence = Vec::new();
    push_evidence(
        &mut evidence,
        format!("{} at {}", alert.tool.name, location),
    );
    push_evidence(
        &mut evidence,
        alert.most_recent_instance.message.text.clone(),
    );
    if !alert.most_recent_instance.ref_.trim().is_empty() {
        push_evidence(
            &mut evidence,
            format!("Observed on {}", alert.most_recent_instance.ref_),
        );
    }

    VulnerabilityFinding {
        key: format!("code-scanning:{}", alert.number),
        source: "code_scanning".into(),
        recommendation,
        severity: severity.clone(),
        score,
        title,
        summary: if !alert.rule.description.trim().is_empty() {
            alert.rule.description
        } else if !alert.most_recent_instance.message.text.trim().is_empty() {
            alert.most_recent_instance.message.text.clone()
        } else {
            "GitHub code scanning flagged a live security finding.".into()
        },
        owner_hint: owner_hint.into(),
        location,
        package_name: String::new(),
        ecosystem: String::new(),
        reachability: reachability.into(),
        next_action: format!(
            "Inspect {} with the {}, validate exploitability, and decide whether to patch immediately or add a bounded mitigation.",
            alert.most_recent_instance.location.path.trim(),
            owner_hint
        ),
        tool_name: alert.tool.name,
        html_url: alert.html_url,
        created_at: if !alert.updated_at.trim().is_empty() {
            alert.updated_at
        } else {
            alert.created_at.clone()
        },
        identifiers,
        evidence,
        references: Vec::new(),
        score_parts,
        opened_at: alert.created_at,
        ..VulnerabilityFinding::default()
    }
}

fn dependabot_to_finding(alert: github::GitHubDependabotAlert) -> VulnerabilityFinding {
    let package_name = if !alert.dependency.package.name.trim().is_empty() {
        alert.dependency.package.name.clone()
    } else {
        alert.security_vulnerability.package.name.clone()
    };
    let ecosystem = if !alert.dependency.package.ecosystem.trim().is_empty() {
        alert.dependency.package.ecosystem.clone()
    } else {
        alert.security_vulnerability.package.ecosystem.clone()
    };
    let severity = dependabot_severity(&alert).to_string();
    let reachability =
        dependency_reachability(&alert.dependency.manifest_path, &alert.dependency.scope)
            .to_string();
    let owner_hint = owner_hint_for_path(&alert.dependency.manifest_path);
    let score_parts = dependency_alert_score(&alert, &severity, &reachability);
    let score = total(&score_parts);
    let recommendation = recommend(score, &severity);
    let summary = alert.security_advisory.summary.clone();
    let title = format!(
        "{} vulnerability in {}",
        severity.to_ascii_uppercase(),
        package_name
    );

    let mut identifiers = Vec::new();
    if !alert.security_advisory.ghsa_id.trim().is_empty() {
        identifiers.push(alert.security_advisory.ghsa_id.clone());
    }
    if !alert.security_advisory.cve_id.trim().is_empty() {
        identifiers.push(alert.security_advisory.cve_id.clone());
    }
    identifiers.extend(
        alert
            .security_advisory
            .cwes
            .iter()
            .map(|cwe| cwe.cwe_id.clone())
            .filter(|value| !value.trim().is_empty()),
    );

    let mut evidence = Vec::new();
    push_evidence(
        &mut evidence,
        format!(
            "{} scope in {}",
            if alert.dependency.scope.trim().is_empty() {
                "unknown".into()
            } else {
                alert.dependency.scope.clone()
            },
            alert.dependency.manifest_path
        ),
    );
    if !alert
        .security_vulnerability
        .vulnerable_version_range
        .trim()
        .is_empty()
    {
        push_evidence(
            &mut evidence,
            format!(
                "vulnerable range {}",
                alert.security_vulnerability.vulnerable_version_range
            ),
        );
    }
    if let Some(first_patched) = alert.security_vulnerability.first_patched_version.as_ref() {
        if !first_patched.identifier.trim().is_empty() {
            push_evidence(
                &mut evidence,
                format!("first patched version {}", first_patched.identifier),
            );
        }
    }
    if let Some(epss) = alert.security_advisory.epss.as_ref() {
        if epss.percentage > 0.0 {
            push_evidence(&mut evidence, format!("epss {:.3}", epss.percentage));
        }
    }

    let vulnerable_range = alert
        .security_vulnerability
        .vulnerable_version_range
        .clone();
    let first_patched_version = first_patched_version(&alert).to_string();
    let attack_likelihood = alert
        .security_advisory
        .epss
        .as_ref()
        .map(|epss| epss.percentage);

    VulnerabilityFinding {
        key: format!("dependency-alert:{}", alert.number),
        source: "dependency_alert".into(),
        recommendation,
        severity,
        score,
        title,
        summary,
        owner_hint: owner_hint.into(),
        location: alert.dependency.manifest_path.clone(),
        package_name,
        ecosystem,
        reachability,
        next_action: dependency_next_action(&alert, owner_hint),
        tool_name: "Dependabot".into(),
        html_url: alert.html_url,
        created_at: if !alert.updated_at.trim().is_empty() {
            alert.updated_at
        } else {
            alert.created_at.clone()
        },
        identifiers,
        evidence,
        references: alert
            .security_advisory
            .references
            .into_iter()
            .map(|item| item.url)
            .filter(|value| !value.trim().is_empty())
            .take(6)
            .collect(),
        score_parts,
        opened_at: alert.created_at,
        vulnerable_range,
        first_patched_version,
        attack_likelihood,
    }
}

fn dependency_next_action(alert: &github::GitHubDependabotAlert, owner_hint: &str) -> String {
    let target = alert
        .security_vulnerability
        .first_patched_version
        .as_ref()
        .map(|item| item.identifier.clone())
        .filter(|value| !value.trim().is_empty());

    if let Some(version) = target {
        format!(
            "Ask the {} to move {} in {} to at least {}, then validate the upgrade path and rollout risk.",
            owner_hint,
            alert.dependency.package.name,
            alert.dependency.manifest_path,
            version
        )
    } else {
        format!(
            "Ask the {} to triage {} in {} and decide whether to patch, mitigate, or temporarily accept the risk.",
            owner_hint,
            alert.dependency.package.name,
            alert.dependency.manifest_path
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_reports_mixed_permission_and_disabled_security_feeds() {
        let warnings = vec![
            "Code scanning alerts could not be read for owner/repo: GitHub GET /repos/owner/repo/code-scanning/alerts -> 403 Forbidden [missing_token_scope]: Resource not accessible by personal access token".to_string(),
            "Dependency alerts could not be read for owner/repo: GitHub GET /repos/owner/repo/dependabot/alerts -> 403 Forbidden [feature_disabled]: Dependabot alerts are disabled for this repository.".to_string(),
        ];

        let summary = build_summary(
            "owner/repo",
            &VulnMetrics::default(),
            &warnings,
            Feeds::default(),
            None,
        );

        assert!(summary.contains("one feed needs token access"));
        assert!(summary.contains("another feed is disabled"));
        assert!(summary.contains("Code scanning alerts read"));
        assert!(summary.contains("Dependabot alerts read"));
        assert!(summary.contains("owner/repo"));
    }

    #[test]
    fn a_feed_that_was_switched_off_is_not_reported_as_clean() {
        let feeds = Feeds {
            code_scanning: FeedState::NotAsked,
            dependency_alerts: FeedState::Read,
        };
        let summary = build_summary("owner/repo", &VulnMetrics::default(), &[], feeds, None);
        assert!(summary.contains("did not read code scanning alerts"));
    }
}
