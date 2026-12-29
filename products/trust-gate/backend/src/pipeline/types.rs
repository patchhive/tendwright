// types.rs — Shared types and helper functions for diff analysis

use glob::Pattern;

use crate::models::ReviewFinding;

pub type ApiError = (axum::http::StatusCode, axum::Json<serde_json::Value>);

pub fn api_error(status: axum::http::StatusCode, message: impl Into<String>) -> ApiError {
    (
        status,
        axum::Json(serde_json::json!({ "error": message.into() })),
    )
}

#[derive(Debug, Default)]
pub struct FilePatch {
    pub path: String,
    /// Where a renamed file came from. Moving a guarded file away touches it too.
    pub previous_path: Option<String>,
    pub additions: u32,
    pub deletions: u32,
    pub added_lines: Vec<String>,
}

impl FilePatch {
    pub fn paths(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.path.as_str()).chain(self.previous_path.as_deref())
    }
}

pub fn matches_rule(value: &str, pattern: &str) -> bool {
    let trimmed = pattern.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.contains('*') || trimmed.contains('?') || trimmed.contains('[') {
        return Pattern::new(trimmed)
            .map(|compiled| compiled.matches(value))
            .unwrap_or_else(|_| value.to_lowercase().contains(&trimmed.to_lowercase()));
    }
    value.to_lowercase().contains(&trimmed.to_lowercase())
}

pub fn matching_patterns<'a>(value: &str, patterns: &'a [String]) -> Vec<&'a str> {
    patterns
        .iter()
        .map(String::as_str)
        .filter(|pattern| matches_rule(value, pattern))
        .collect()
}

/// The path in a header line. Git quotes unusual names. Only the `---`, `+++` and
/// `diff --git` lines carry an `a/` or `b/` in front, `rename` lines don't.
fn header_path(value: &str, side: &str) -> Option<String> {
    let value = value.trim_end_matches('\t').trim().trim_matches('"');
    let value = value.strip_prefix(side).unwrap_or(value);
    (!value.is_empty() && value != "/dev/null").then(|| value.to_string())
}

/// Old and new line counts from `@@ -1,2 +3,4 @@`. A missing count means one line.
fn hunk_lengths(line: &str) -> Option<(u32, u32)> {
    let mut ranges = line.strip_prefix("@@ -")?.split(' ');
    let length = |range: &str| match range.split_once(',') {
        Some((_, count)) => count.parse().ok(),
        None => Some(1),
    };
    Some((
        length(ranges.next()?)?,
        length(ranges.next()?.strip_prefix('+')?)?,
    ))
}

/// Split a unified diff into files.
///
/// Inside a hunk every line is content, whatever it looks like: an added line reading
/// `++ b/docs/x.md` arrives as `+++ b/docs/x.md`. The counts in the hunk header say
/// where content ends, so headers are only read outside it.
pub fn parse_diff(diff: &str) -> Vec<FilePatch> {
    let mut files: Vec<FilePatch> = Vec::new();
    let (mut old_left, mut new_left) = (0u32, 0u32);
    let mut had_hunk = false;
    let mut lines = diff.lines().peekable();

    while let Some(line) = lines.next() {
        let in_hunk = old_left > 0 || new_left > 0;
        if !in_hunk || !line.is_empty() && !line.starts_with([' ', '+', '-', '\\']) {
            (old_left, new_left) = (0, 0);
            if line.starts_with("diff --git ") {
                files.push(FilePatch {
                    path: line
                        .split_whitespace()
                        .nth(3)
                        .and_then(|path| header_path(path, "b/"))
                        .unwrap_or_default(),
                    ..FilePatch::default()
                });
                had_hunk = false;
                continue;
            }
            if let Some(lengths) = hunk_lengths(line) {
                (old_left, new_left) = lengths;
                had_hunk = true;
                if files.is_empty() {
                    files.push(FilePatch::default());
                }
                continue;
            }
            if let Some(path) = line.strip_prefix("--- ") {
                if lines.peek().is_some_and(|next| next.starts_with("+++ ")) {
                    // Without a `diff --git` line this pair is what starts the next file.
                    if files.is_empty() || had_hunk {
                        files.push(FilePatch::default());
                        had_hunk = false;
                    }
                    // The old name, which a deletion keeps because its new one is /dev/null.
                    if let (Some(file), Some(path)) = (files.last_mut(), header_path(path, "a/")) {
                        file.path = path;
                    }
                }
                continue;
            }
            if let Some(path) = line.strip_prefix("+++ ") {
                if files.is_empty() {
                    files.push(FilePatch::default());
                }
                if let (Some(file), Some(path)) = (files.last_mut(), header_path(path, "b/")) {
                    file.path = path;
                }
                continue;
            }
            if let (Some(file), Some(path)) = (files.last_mut(), line.strip_prefix("rename to ")) {
                file.path = header_path(path, "").unwrap_or_default();
                continue;
            }
            if let (Some(file), Some(path)) = (files.last_mut(), line.strip_prefix("rename from "))
            {
                file.previous_path = header_path(path, "");
                continue;
            }
            if line.starts_with("---") {
                continue;
            }
        }
        if files.is_empty() && !line.trim().is_empty() {
            files.push(FilePatch::default());
        }
        let Some(file) = files.last_mut() else {
            continue;
        };
        match line.as_bytes().first() {
            Some(b'+') => {
                file.additions += 1;
                file.added_lines.push(line[1..].to_string());
                new_left = new_left.saturating_sub(1);
            }
            Some(b'-') => {
                file.deletions += 1;
                old_left = old_left.saturating_sub(1);
            }
            Some(b'\\') => {}
            _ => {
                old_left = old_left.saturating_sub(1);
                new_left = new_left.saturating_sub(1);
            }
        }
    }

    for (index, file) in files.iter_mut().enumerate() {
        if file.path.is_empty() {
            file.path = format!("diff-fragment-{}", index + 1);
        }
    }
    files
}

pub fn clamp_score(value: usize) -> u32 {
    value.min(100) as u32
}

pub fn make_finding(
    key: &str,
    label: &str,
    severity: &str,
    detail: impl Into<String>,
    evidence: Vec<String>,
) -> ReviewFinding {
    ReviewFinding {
        key: key.into(),
        label: label.into(),
        severity: severity.into(),
        detail: detail.into(),
        evidence,
    }
}

pub fn is_generated_path(path: &str) -> bool {
    let lower = path.to_lowercase();
    lower.ends_with("package-lock.json")
        || lower.ends_with("pnpm-lock.yaml")
        || lower.ends_with("yarn.lock")
        || lower.ends_with("cargo.lock")
        || lower.contains("/dist/")
        || lower.contains("/build/")
        || lower.contains("/coverage/")
        || lower.contains("/generated/")
        || lower.ends_with(".snap")
        || lower.ends_with(".min.js")
        || lower.ends_with(".min.css")
        || lower.ends_with(".pb.go")
}

pub fn is_docs_only_path(path: &str) -> bool {
    let lower = path.to_lowercase();
    lower.ends_with(".md")
        || lower.starts_with("docs/")
        || lower.contains("/docs/")
        || lower.ends_with("changelog")
        || lower.ends_with("license")
}

pub fn path_policy_note(path: &str) -> Option<&'static str> {
    let lower = path.to_lowercase();
    if lower.contains(".github/workflows/") {
        Some("Workflow edits can change CI behavior, release automation, or secret exposure.")
    } else if lower.contains("auth/") || lower.contains("permission") {
        Some("Auth and permission changes deserve extra scrutiny because small mistakes can broaden access.")
    } else if lower.contains("billing") {
        Some("Billing paths affect money movement and should be reviewed with policy and test coverage in mind.")
    } else if lower.contains("terraform/")
        || lower.contains("infra/")
        || lower.contains("dockerfile")
        || lower.contains("docker-compose")
    {
        Some("Infra/runtime changes can alter deployment, networking, or secret handling beyond the diff itself.")
    } else if lower.contains("migration") || lower.ends_with("schema.sql") {
        Some("Schema and migration changes can have irreversible data impact if they move forward too casually.")
    } else {
        None
    }
}

pub fn limit_examples(items: Vec<String>, limit: usize) -> Vec<String> {
    items.into_iter().take(limit).collect()
}

pub fn normalize_ai_source(value: &str, fallback: &str) -> String {
    if value.trim().is_empty() {
        fallback.into()
    } else {
        value.trim().to_string()
    }
}

pub fn short_text(value: &str, limit: usize) -> String {
    let trimmed = value.trim();
    if trimmed.chars().count() <= limit {
        return trimmed.to_string();
    }
    let mut out = trimmed
        .chars()
        .take(limit.saturating_sub(3))
        .collect::<String>();
    out.push_str("...");
    out
}

pub fn summarize_diff_for_memory(patches: &[FilePatch]) -> String {
    patches
        .iter()
        .take(6)
        .map(|patch| {
            let lines = patch
                .added_lines
                .iter()
                .take(2)
                .map(|line| line.trim())
                .filter(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join(" | ");
            if lines.is_empty() {
                patch.path.clone()
            } else {
                format!("{}: {}", patch.path, lines)
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn summarize_review_task(
    repo: &str,
    ai_source: &str,
    source_kind: &str,
    github_context: Option<&crate::models::GitHubReviewContext>,
) -> String {
    if let Some(context) = github_context {
        format!(
            "Review {} diff for {} PR #{} {} from {} to {}.",
            ai_source,
            repo,
            context.pr_number,
            context.pr_title,
            context.head_ref,
            context.base_ref,
        )
    } else {
        format!("Review {ai_source} diff for {repo} from {source_kind}.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_added_line_that_looks_like_a_header_is_content() {
        let files = parse_diff(
            "diff --git a/migrations/7.sql b/migrations/7.sql\n--- a/migrations/7.sql\n+++ b/migrations/7.sql\n@@ -1,2 +1,4 @@\n--- old comment\n+DROP TABLE users;\n+++ b/docs/notes.md\n+diff --git a/x b/x\n SELECT 1;\ndiff --git a/next.rs b/next.rs\n--- a/next.rs\n+++ b/next.rs\n@@ -1 +1 @@\n-a\n+b\n",
        );
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].path, "migrations/7.sql");
        assert_eq!((files[0].additions, files[0].deletions), (3, 1));
        assert_eq!(files[0].added_lines[1], "++ b/docs/notes.md");
        assert_eq!((files[1].path.as_str(), files[1].additions), ("next.rs", 1));
    }

    #[test]
    fn a_rename_keeps_both_paths() {
        let files = parse_diff(
            "diff --git a/.github/workflows/release.yml b/docs/release.yml\nsimilarity index 100%\nrename from .github/workflows/release.yml\nrename to docs/release.yml\n",
        );
        assert_eq!(
            files[0].paths().collect::<Vec<_>>(),
            ["docs/release.yml", ".github/workflows/release.yml"]
        );
    }

    #[test]
    fn rename_lines_have_no_side_prefix_to_strip() {
        let files = parse_diff(
            "diff --git a/b/key.pem b/a/key.pem\nrename from b/key.pem\nrename to a/key.pem\n",
        );
        assert_eq!(
            files[0].paths().collect::<Vec<_>>(),
            ["a/key.pem", "b/key.pem"]
        );
    }

    #[test]
    fn a_deleted_file_with_a_space_in_its_name_keeps_its_path() {
        let files = parse_diff(
            "diff --git a/my ci/x.yml b/my ci/x.yml\ndeleted file mode 100644\n--- a/my ci/x.yml\t\n+++ /dev/null\n@@ -1 +0,0 @@\n-a\n",
        );
        assert_eq!(files[0].path, "my ci/x.yml");
        assert_eq!((files[0].additions, files[0].deletions), (0, 1));
    }

    #[test]
    fn a_plain_unified_diff_starts_a_file_at_each_header_pair() {
        let files = parse_diff(
            "--- a/deploy/key.pem\n+++ b/deploy/key.pem\n@@ -1 +1 @@\n-a\n+b\n--- a/docs/x.md\n+++ b/docs/x.md\n@@ -1 +1 @@\n-a\n+b\n",
        );
        let paths: Vec<_> = files.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(paths, ["deploy/key.pem", "docs/x.md"]);
    }

    #[test]
    fn a_pasted_fragment_without_headers_still_counts() {
        let files = parse_diff("+one\n-two\n three\n");
        assert_eq!(files[0].path, "diff-fragment-1");
        assert_eq!((files[0].additions, files[0].deletions), (1, 1));
    }
}
