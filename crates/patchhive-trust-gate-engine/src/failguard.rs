//! What RepoMemory gets to learn from a review.

use patchhive_product_core::repo_memory::{submit_failguard_candidate, FailGuardCandidateRequest};
use sha2::{Digest, Sha256};
use tracing::warn;

use crate::models::{GitHubReviewContext, ReviewResult};

use crate::diff::short_text;

/// Answers with the id of the candidate, so that a page can lead to it. A failure that
/// FailGuard knows already has the id it always had.
pub async fn publish_failguard_candidate(
    client: &reqwest::Client,
    review: &ReviewResult,
) -> Option<String> {
    let candidate = build_failguard_candidate_from_review(review)?;

    match submit_failguard_candidate(client, &candidate).await {
        Ok(Some(saved)) => {
            tracing::info!(
                "Submitted FailGuard candidate for TrustGate review {} ({})",
                review.id,
                review.recommendation
            );
            saved.candidate["id"].as_str().map(String::from)
        }
        Ok(None) => None,
        Err(err) => {
            warn!(
                "FailGuard candidate submission failed for TrustGate review {}: {err}",
                review.id
            );
            None
        }
    }
}

fn pr_url(github: Option<&GitHubReviewContext>) -> Option<&str> {
    github
        .map(|github| github.pr_url.trim())
        .filter(|url| !url.is_empty())
}

/// What counts as one change. Later pushes to a pull request are the same one, and so is
/// the same pasted diff.
pub fn incident_ref(review: &ReviewResult) -> String {
    change_ref(&review.diff, review.github.as_ref())
}

/// [`incident_ref`], before there is a review.
pub fn change_ref(diff: &str, github: Option<&GitHubReviewContext>) -> String {
    pr_url(github)
        .map(String::from)
        .unwrap_or_else(|| format!("diff:{}", hex(&Sha256::digest(diff.trim().as_bytes()))))
}

fn build_failguard_candidate_from_review(
    review: &ReviewResult,
) -> Option<FailGuardCandidateRequest> {
    // An existing guardrail is not a new failure. Learning from it would make guardrails
    // that create more guardrails.
    let findings = review
        .findings
        .iter()
        .filter(|f| {
            !matches!(
                f.key.as_str(),
                "failguard_policy" | "repo_memory_unavailable"
            )
        })
        .collect::<Vec<_>>();
    let count = |severity: &str| findings.iter().filter(|f| f.severity == severity).count();
    let (blockers, warnings) = (count("block"), count("warn"));
    let severity = if blockers > 0 {
        "block"
    } else if warnings > 0 {
        "warn"
    } else {
        return None;
    };

    let top_findings = findings
        .iter()
        .filter(|f| f.severity == severity)
        .chain(findings.iter().filter(|f| f.severity != severity))
        .take(4)
        .collect::<Vec<_>>();
    let top_label = top_findings
        .first()
        .map(|f| f.label.as_str())
        .unwrap_or("review risk");
    let source_ref = pr_url(review.github.as_ref())
        .unwrap_or(&review.id)
        .to_string();
    let incident_ref = incident_ref(review);

    let mut evidence = vec![
        format!("TrustGate review {}", review.id),
        format!(
            "Recommendation: {} - risk score {}",
            review.recommendation, review.risk_score
        ),
        format!(
            "Scope: {} files, +{}, -{}",
            review.metrics.files_changed, review.metrics.additions, review.metrics.deletions
        ),
    ];
    if let Some(gh) = review.github.as_ref() {
        if !gh.pr_url.trim().is_empty() {
            evidence.push(gh.pr_url.clone());
        }
        evidence.push(format!("GitHub PR #{}: {}", gh.pr_number, gh.pr_title));
    }
    if let Some(report) = review.github_report.as_ref() {
        for url in [&report.comment_url, &report.check_url, &report.status_url] {
            if !url.trim().is_empty() {
                evidence.push(url.clone());
            }
        }
    }
    for finding in &top_findings {
        evidence.push(format!("{}: {}", finding.label, finding.detail));
        evidence.extend(finding.evidence.iter().take(2).cloned());
    }
    evidence.sort();
    evidence.dedup();

    // The review's own summary also counts what was left out above.
    let review_summary = if findings.len() == review.findings.len() {
        format!("{} ", review.summary)
    } else {
        String::new()
    };
    let risky_paths = review
        .files
        .iter()
        .filter(|f| f.status == "warn" || f.status == "block")
        .map(|f| f.path.clone())
        .take(12)
        .collect::<Vec<_>>();
    // Missing tests and size limits mark no single file. A lesson without paths would
    // apply to every change, so name the files that were changed.
    let affected_paths = if risky_paths.is_empty() {
        review
            .files
            .iter()
            .map(|f| f.path.clone())
            .take(12)
            .collect()
    } else {
        risky_paths
    };
    let finding_labels = if top_findings.is_empty() {
        "the recorded TrustGate findings".into()
    } else {
        top_findings
            .iter()
            .map(|f| f.label.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };

    Some(FailGuardCandidateRequest {
        repo: review.repo.clone(),
        source_type: format!("trustgate-{severity}"),
        source_ref,
        incident_ref,
        title: short_text(&format!("TrustGate {}: {}", severity.to_uppercase(), top_label), 140),
        outcome: short_text(
            &format!("{review_summary}TrustGate found {blockers} blockers and {warnings} warnings."),
            320,
        ),
        lesson: short_text(
            &format!("A previous TrustGate {} showed this repo should preserve guardrails for {} before similar AI-generated diffs proceed.", severity, finding_labels),
            260,
        ),
        prevention: short_text(
            &format!("Before accepting similar diffs, resolve or explicitly override {} and verify the affected paths have the expected tests or reviewer coverage.", finding_labels),
            260,
        ),
        affected_paths,
        evidence,
        confidence: Some(if severity == "block" { 90.0 } else { 78.0 }),
    })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{RepoRuleSet, ReviewFinding};
    use crate::review::review_diff;

    const DIFF: &str = "diff --git a/docs/a.md b/docs/a.md\n--- a/docs/a.md\n+++ b/docs/a.md\n@@ -1 +1 @@\n-old\n+new\n";

    fn finding(key: &str, severity: &str) -> ReviewFinding {
        ReviewFinding {
            key: key.into(),
            label: format!("label {key}"),
            severity: severity.into(),
            detail: String::new(),
            evidence: Vec::new(),
        }
    }

    async fn review(findings: Vec<ReviewFinding>) -> ReviewResult {
        let mut review = review_diff(
            &reqwest::Client::new(),
            "acme/app",
            DIFF,
            "test",
            RepoRuleSet::default(),
            "diff",
            None,
        )
        .await;
        review.recommendation = "block".into();
        for file in &mut review.files {
            file.status = "safe".into();
        }
        review.findings = findings;
        review
    }

    #[tokio::test]
    async fn a_guardrail_match_alone_is_not_a_new_failure() {
        let review = review(vec![finding("failguard_policy", "block")]).await;
        assert!(build_failguard_candidate_from_review(&review).is_none());
    }

    #[tokio::test]
    async fn a_candidate_describes_only_what_the_guardrail_did_not_cause() {
        let review = review(vec![
            finding("failguard_policy", "block"),
            finding("missing_tests", "warn"),
        ])
        .await;
        let candidate = build_failguard_candidate_from_review(&review).expect("a candidate");
        assert_eq!(candidate.source_type, "trustgate-warn");
        assert_eq!(candidate.title, "TrustGate WARN: label missing_tests");
        assert_eq!(
            candidate.outcome,
            "TrustGate found 0 blockers and 1 warnings."
        );
    }

    #[tokio::test]
    async fn reviewing_the_same_diff_again_reports_the_same_failure() {
        let incident = |review: &ReviewResult| {
            build_failguard_candidate_from_review(review)
                .expect("a candidate")
                .incident_ref
        };
        let first = review(vec![finding("missing_tests", "block")]).await;
        let mut second = review(vec![finding("missing_tests", "block")]).await;
        assert_ne!(first.id, second.id);
        assert_eq!(incident(&first), incident(&second));
        second.diff.push_str("+more\n");
        assert_ne!(incident(&first), incident(&second));
    }

    #[tokio::test]
    async fn changed_files_are_named_when_no_file_is_marked() {
        let review = review(vec![finding("missing_tests", "block")]).await;
        let candidate = build_failguard_candidate_from_review(&review).expect("a candidate");
        assert_eq!(candidate.affected_paths, ["docs/a.md"]);
    }
}
