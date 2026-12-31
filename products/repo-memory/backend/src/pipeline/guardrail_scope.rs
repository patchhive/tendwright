// guardrail_scope.rs - Decides which changes a FailGuard lesson applies to

use std::collections::HashSet;

use crate::models::{FailGuardGuardrail, MemoryEntry};

use super::utils::{path_bucket, tokenize_context};

/// What a guardrail and a change have in common, when the guardrail applies.
#[derive(Debug, PartialEq, Eq)]
pub struct GuardrailScopeMatch {
    pub paths: Vec<String>,
    pub terms: Vec<String>,
}

/// A guardrail that names files applies only to changes that touch them. Shared words
/// decide only when the caller does not know the changed files.
pub fn match_guardrail_scope(
    guardrail: &FailGuardGuardrail,
    consumer: &str,
    changed_paths: &[String],
    context_text: &str,
) -> Option<GuardrailScopeMatch> {
    let paths = matching_paths(guardrail, changed_paths);
    let terms = matching_terms(guardrail, context_text);
    let paths_unknown = changed_paths.iter().all(|path| path.trim().is_empty());
    let applies = guardrail.affected_paths.is_empty()
        || !paths.is_empty()
        || (paths_unknown && terms.len() >= 2)
        // A release covers the whole repository.
        || consumer == "release-sentry";
    applies.then_some(GuardrailScopeMatch { paths, terms })
}

/// Drops the memory copy of each lesson whose guardrail does not apply to this change.
/// The copy has no files of its own, so returning it would apply the lesson everywhere.
/// A consumer that gets no guardrail for the lesson keeps the memory.
pub fn drop_out_of_scope_lessons(
    memories: Vec<MemoryEntry>,
    guardrails: &[FailGuardGuardrail],
    consumer: &str,
    changed_paths: &[String],
    context_text: &str,
) -> Vec<MemoryEntry> {
    let out_of_scope: HashSet<&str> = guardrails
        .iter()
        .filter(|guardrail| {
            guardrail
                .suggestions
                .iter()
                .any(|suggestion| suggestion.consumer == consumer)
                && match_guardrail_scope(guardrail, consumer, changed_paths, context_text).is_none()
        })
        .map(|guardrail| guardrail.memory_ref.as_str())
        .collect();
    memories
        .into_iter()
        .filter(|entry| !out_of_scope.contains(entry.memory_ref.as_str()))
        .collect()
}

fn matching_paths(guardrail: &FailGuardGuardrail, changed_paths: &[String]) -> Vec<String> {
    let mut matches = changed_paths
        .iter()
        .filter(|path| {
            let path = path.trim().trim_start_matches("./").to_ascii_lowercase();
            let bucket = path_bucket(&path).to_ascii_lowercase();
            let holds_the_test = guardrail
                .guard
                .as_ref()
                .is_some_and(|guard| guard.path.eq_ignore_ascii_case(&path));
            holds_the_test
                || guardrail.affected_paths.iter().any(|candidate| {
                    let candidate = candidate.to_ascii_lowercase();
                    path == candidate
                        || path.starts_with(&(candidate.clone() + "/"))
                        || candidate.starts_with(&(path.clone() + "/"))
                        || bucket == candidate
                })
        })
        .cloned()
        .collect::<Vec<_>>();
    matches.sort();
    matches.dedup();
    matches
}

fn matching_terms(guardrail: &FailGuardGuardrail, context_text: &str) -> Vec<String> {
    let mut matches = tokenize_context(&format!("{} {}", guardrail.title, guardrail.prevention))
        .into_iter()
        .filter(|term| context_text.contains(term))
        .collect::<Vec<_>>();
    matches.sort();
    matches.truncate(4);
    matches
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::FailGuardLessonRequest;
    use crate::pipeline::failguard::compile_failguard_guardrail;

    const CONTEXT: &str = "github reported an unstable state for this blocker";

    fn lesson(paths: &[&str]) -> (FailGuardGuardrail, MemoryEntry) {
        let entry = MemoryEntry {
            memory_ref: "lesson".into(),
            disposition: "policy".into(),
            pinned: true,
            ..MemoryEntry::default()
        };
        let request = FailGuardLessonRequest {
            repo: "patchhive/example".into(),
            title: "GitHub called pull requests unstable".into(),
            outcome: "A ready pull request was held.".into(),
            lesson: "Unstable is not blocked.".into(),
            prevention: "Do not treat the unstable state as a blocker.".into(),
            affected_paths: paths.iter().map(|path| path.to_string()).collect(),
            evidence: Vec::new(),
            disposition: "policy".into(),
            pinned: true,
            whole_repo: false,
            guard: None,
        };
        (compile_failguard_guardrail(&request, &entry, ""), entry)
    }

    fn applies(guardrail: &FailGuardGuardrail, consumer: &str, changed: &[&str]) -> bool {
        let changed: Vec<String> = changed.iter().map(|path| path.to_string()).collect();
        match_guardrail_scope(guardrail, consumer, &changed, CONTEXT).is_some()
    }

    fn kept(lesson: &(FailGuardGuardrail, MemoryEntry), consumer: &str, changed: &str) -> usize {
        drop_out_of_scope_lessons(
            vec![lesson.1.clone()],
            std::slice::from_ref(&lesson.0),
            consumer,
            &[changed.to_string()],
            CONTEXT,
        )
        .len()
    }

    #[test]
    fn a_change_to_the_test_of_a_lesson_is_in_scope() {
        let (mut guardrail, _) = lesson(&["src/bill.rs"]);
        assert!(!applies(&guardrail, "trust-gate", &["tests/Bill.rs"]));
        guardrail.guard = Some(patchhive_product_core::lesson_guard::LessonGuard {
            path: "tests/Bill.rs".into(),
            ..Default::default()
        });
        assert!(applies(&guardrail, "trust-gate", &["tests/Bill.rs"]));
        assert!(!applies(&guardrail, "trust-gate", &["tests/other.rs"]));
    }

    #[test]
    fn shared_words_do_not_widen_a_guardrail_that_names_files() {
        let (guardrail, _) = lesson(&["src/assess.rs"]);
        assert!(!applies(&guardrail, "trust-gate", &["docs/guide.md"]));
        assert!(applies(
            &guardrail,
            "trust-gate",
            &["docs/guide.md", "src/assess.rs"]
        ));
    }

    #[test]
    fn a_named_folder_covers_the_files_inside_it() {
        let (guardrail, _) = lesson(&["src/billing"]);
        assert!(applies(&guardrail, "trust-gate", &["src/billing/total.rs"]));
        assert!(!applies(
            &guardrail,
            "trust-gate",
            &["src/billing_old/total.rs"]
        ));
    }

    #[test]
    fn shared_words_decide_when_the_changed_files_are_unknown() {
        let (guardrail, _) = lesson(&["src/assess.rs"]);
        assert!(applies(&guardrail, "repo-reaper", &[]));
        assert!(match_guardrail_scope(&guardrail, "repo-reaper", &[], "add a logo").is_none());
    }

    #[test]
    fn lessons_without_files_and_releases_stay_repository_wide() {
        assert!(applies(&lesson(&[]).0, "trust-gate", &["docs/guide.md"]));
        assert!(applies(
            &lesson(&["src/assess.rs"]).0,
            "release-sentry",
            &["docs/guide.md"]
        ));
    }

    #[test]
    fn the_memory_copy_of_a_lesson_follows_its_guardrail() {
        let scoped = lesson(&["src/assess.rs"]);
        for consumer in ["trust-gate", "repo-reaper", "merge-keeper"] {
            assert_eq!(kept(&scoped, consumer, "docs/guide.md"), 0, "{consumer}");
            assert_eq!(kept(&scoped, consumer, "src/assess.rs"), 1, "{consumer}");
        }
        // No guardrail is compiled for this consumer, so the memory is all it gets.
        assert_eq!(kept(&scoped, "review-bee", "docs/guide.md"), 1);
        assert_eq!(kept(&lesson(&[]), "trust-gate", "docs/guide.md"), 1);
    }

    #[test]
    fn other_memories_are_never_dropped() {
        let (guardrail, _) = lesson(&["src/assess.rs"]);
        let convention = MemoryEntry {
            memory_ref: "convention".into(),
            pinned: true,
            ..MemoryEntry::default()
        };
        assert_eq!(
            kept(&(guardrail, convention), "trust-gate", "docs/guide.md"),
            1
        );
    }
}
