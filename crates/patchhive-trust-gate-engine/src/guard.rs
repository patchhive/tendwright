//! Whether a change keeps the test that guards a lesson.

use std::{future::Future, pin::Pin};

use patchhive_product_core::lesson_guard::{squash, GuardState, LessonGuard};

use crate::diff::FilePatch;

/// Reads a file as it is after the change. `None` when it is not there.
pub type ReadFile<'a> = dyn Fn(String) -> Pin<Box<dyn Future<Output = anyhow::Result<Option<String>>> + Send + 'a>>
    + Send
    + Sync
    + 'a;

/// Files to look through for a test that moved.
const MOVE_LIMIT: usize = 5;

/// What the diff alone shows. A diff has no whole files, so a change to the test's file is
/// often `Unread`.
pub fn state_in_diff(guard: &LessonGuard, patches: &[FilePatch]) -> GuardState {
    if !touches(guard, patches) {
        return GuardState::Kept;
    }
    // Moved in one piece, or a whole file under a new name.
    if let Some(patch) = patches
        .iter()
        .find(|patch| guard.is_in(&patch.added_lines.join("\n")))
    {
        return kept_unless_switched_off(guard, &patch.added_lines.join("\n"), patch);
    }
    if name_removed(guard, patches) && !name_added(guard, patches) {
        return GuardState::Removed;
    }
    GuardState::Unread
}

/// The same with the files at hand.
pub async fn state_in_files(
    guard: &LessonGuard,
    patches: &[FilePatch],
    read_file: &ReadFile<'_>,
) -> GuardState {
    if !touches(guard, patches) {
        return GuardState::Kept;
    }
    let name = squash(&guard.name_line());
    let own = patches.iter().filter(|patch| patch.touches(&guard.path));
    let moved_to = patches
        .iter()
        .filter(|patch| !patch.touches(&guard.path) && has_line(&patch.added_lines, &name))
        .take(MOVE_LIMIT);
    let (mut unread, mut name_left) = (false, false);
    for patch in own.chain(moved_to) {
        match read_file(patch.path.clone()).await {
            Ok(Some(file)) if guard.is_in(&file) => {
                return kept_unless_switched_off(guard, &file, patch)
            }
            Ok(Some(file)) => name_left |= squash(&file).contains(&name),
            Ok(None) => {}
            Err(error) => {
                tracing::warn!("could not read {} to look for a guard: {error}", patch.path);
                unread = true;
            }
        }
    }
    if unread {
        GuardState::Unread
    } else if name_removed(guard, patches) && !name_left {
        GuardState::Removed
    } else {
        // Edited, or saved from a newer commit than this change started from.
        GuardState::Changed
    }
}

/// For a caller that also asks whether the test passed. A branch from before the test does
/// not have it, and then its check says nothing about the lesson.
pub async fn state_at_head(
    guard: &LessonGuard,
    patches: &[FilePatch],
    read_file: &ReadFile<'_>,
) -> GuardState {
    if touches(guard, patches) {
        return state_in_files(guard, patches, read_file).await;
    }
    match read_file(guard.path.clone()).await {
        Ok(Some(file)) if guard.is_in(&file) => GuardState::Kept,
        Ok(_) => GuardState::Changed,
        Err(error) => {
            tracing::warn!("could not read {} to look for a guard: {error}", guard.path);
            GuardState::Unread
        }
    }
}

fn touches(guard: &LessonGuard, patches: &[FilePatch]) -> bool {
    patches.iter().any(|patch| patch.touches(&guard.path))
}

fn kept_unless_switched_off(guard: &LessonGuard, file: &str, patch: &FilePatch) -> GuardState {
    let switched_off = guard
        .attributes_above(file)
        .iter()
        .any(|attribute| has_line(&patch.added_lines, &squash(attribute)));
    if switched_off {
        GuardState::Changed
    } else {
        GuardState::Kept
    }
}

fn name_removed(guard: &LessonGuard, patches: &[FilePatch]) -> bool {
    let name = squash(&guard.name_line());
    patches
        .iter()
        .any(|patch| patch.touches(&guard.path) && has_line(&patch.removed_lines, &name))
}

fn name_added(guard: &LessonGuard, patches: &[FilePatch]) -> bool {
    let name = squash(&guard.name_line());
    patches
        .iter()
        .any(|patch| has_line(&patch.added_lines, &name))
}

fn has_line(lines: &[String], squashed: &str) -> bool {
    lines.iter().any(|line| squash(line) == squashed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::parse_diff;

    const TEST: [&str; 4] = [
        "#[test]",
        "fn cents_stay_whole() {",
        "    assert_eq!(total(), 3);",
        "}",
    ];

    fn guard() -> LessonGuard {
        LessonGuard {
            path: "tests/bill.rs".into(),
            text: TEST.join("\n"),
            check: String::new(),
        }
    }

    fn patch(path: &str, removed: &[&str], added: &[&str]) -> String {
        let lines = |sign: &str, lines: &[&str]| {
            lines
                .iter()
                .map(|line| format!("{sign}{line}\n"))
                .collect::<String>()
        };
        format!(
            "diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -1,{} +1,{} @@\n{}{}",
            removed.len(),
            added.len(),
            lines("-", removed),
            lines("+", added)
        )
    }

    /// The state from the diff alone, and with these files.
    async fn states(diff: &str, files: &[(&str, &str)]) -> (GuardState, GuardState) {
        let patches = parse_diff(diff);
        let files = files
            .iter()
            .map(|(path, text)| (path.to_string(), text.to_string()));
        let files = files.collect::<std::collections::HashMap<_, _>>();
        let read = move |path: String| {
            let file = files.get(&path).cloned();
            Box::pin(async move { Ok(file) })
                as Pin<Box<dyn Future<Output = anyhow::Result<Option<String>>> + Send>>
        };
        (
            state_in_diff(&guard(), &patches),
            state_in_files(&guard(), &patches, &read).await,
        )
    }

    #[tokio::test]
    async fn a_change_elsewhere_keeps_the_test() {
        let diff = patch("src/bill.rs", &["a"], &["b"]);
        assert_eq!(
            states(&diff, &[]).await,
            (GuardState::Kept, GuardState::Kept)
        );
    }

    #[tokio::test]
    async fn another_edit_in_the_file_keeps_it_when_the_file_can_be_read() {
        let diff = patch("tests/bill.rs", &["fn a() {}"], &["fn b() {}"]);
        let file = format!("fn b() {{}}\n{}\n", TEST.join("\n"));
        let states = states(&diff, &[("tests/bill.rs", &file)]).await;
        assert_eq!(states, (GuardState::Unread, GuardState::Kept));
    }

    #[tokio::test]
    async fn a_removed_test_is_seen_and_a_moved_one_is_kept() {
        let gone = patch("tests/bill.rs", &TEST, &[]);
        let removed = states(&gone, &[("tests/bill.rs", "")]).await;
        assert_eq!(removed, (GuardState::Removed, GuardState::Removed));
        // The whole file was deleted.
        assert_eq!(states(&gone, &[]).await.1, GuardState::Removed);

        let moved = gone + &patch("tests/money.rs", &[], &TEST);
        let files = [("tests/bill.rs", ""), ("tests/money.rs", &TEST.join("\n"))];
        assert_eq!(
            states(&moved, &files).await,
            (GuardState::Kept, GuardState::Kept)
        );
    }

    #[tokio::test]
    async fn an_edited_or_ignored_test_is_changed() {
        let edited = patch(
            "tests/bill.rs",
            &[TEST[2]],
            &["    assert_eq!(total(), 4);"],
        );
        let file = TEST.join("\n").replace('3', "4");
        let states_of = states(&edited, &[("tests/bill.rs", &file)]).await;
        assert_eq!(states_of, (GuardState::Unread, GuardState::Changed));

        let ignored = patch("tests/bill.rs", &[], &["#[ignore]"]);
        let file = format!("#[ignore]\n{}", TEST.join("\n"));
        let states_of = states(&ignored, &[("tests/bill.rs", &file)]).await;
        assert_eq!(states_of.1, GuardState::Changed);
    }

    #[tokio::test]
    async fn an_old_branch_without_the_test_did_not_remove_it() {
        let diff = patch("tests/bill.rs", &["fn a() {}"], &["fn b() {}"]);
        let states = states(&diff, &[("tests/bill.rs", "fn b() {}")]).await;
        assert_eq!(states.1, GuardState::Changed);

        // It never had the test, so a passing check on it proves nothing.
        let elsewhere = parse_diff(&patch("src/bill.rs", &["a"], &["b"]));
        let read = |_: String| {
            Box::pin(async { Ok(Some("fn b() {}".to_string())) })
                as Pin<Box<dyn Future<Output = anyhow::Result<Option<String>>> + Send>>
        };
        let state = state_at_head(&guard(), &elsewhere, &read).await;
        assert_eq!(state, GuardState::Changed);
        let state = state_in_files(&guard(), &elsewhere, &read).await;
        assert_eq!(state, GuardState::Kept);
    }

    #[tokio::test]
    async fn a_file_that_cannot_be_read_is_not_kept() {
        let diff = patch("tests/bill.rs", &TEST, &[]);
        let read = |_: String| {
            Box::pin(async { Err(anyhow::anyhow!("no answer")) })
                as Pin<Box<dyn Future<Output = anyhow::Result<Option<String>>> + Send>>
        };
        let state = state_in_files(&guard(), &parse_diff(&diff), &read).await;
        assert_eq!(state, GuardState::Unread);
    }
}
