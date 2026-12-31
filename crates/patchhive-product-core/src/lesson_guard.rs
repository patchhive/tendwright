//! The regression test that guards a FailGuard lesson.
//!
//! A lesson that only names files applies to every change of those files. When it also
//! names the test that catches its mistake, a change that keeps the test can go on.

use serde::{Deserialize, Serialize};

const MAX_TEXT: usize = 4_000;
/// Shorter texts, such as a closing brace, turn up everywhere.
const MIN_TEXT: usize = 20;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LessonGuard {
    /// The file that holds the test.
    pub path: String,
    /// The whole test as it stands in the file. Spacing does not matter.
    pub text: String,
    /// The GitHub check that runs the test.
    #[serde(default)]
    pub check: String,
}

/// What a change did to the test.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GuardState {
    /// It is still there, word for word.
    Kept,
    /// It is not there as it was saved, and the change did not remove it whole.
    Changed,
    Removed,
    /// The change touches the test's file, and the file could not be read.
    Unread,
}

/// What GitHub says about the check that runs the test.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckState {
    Passed,
    Failed,
    Pending,
    /// GitHub has no run of it that passed or failed, or the lesson names no check.
    Missing,
}

/// What a commit did to a lesson's test, and how the test's check ended on that commit.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuardResult {
    pub guardrail_id: String,
    pub guard: GuardState,
    pub check: CheckState,
}

impl LessonGuard {
    /// Tidies what was typed in, or says what is wrong with it.
    pub fn checked(&self) -> Result<Self, &'static str> {
        let path = self.path.trim().trim_start_matches("./").to_string();
        let segments = || path.split('/');
        if path.is_empty() || segments().any(|part| part.is_empty() || part == "..") {
            return Err("Name the test's file by its path in the repository.");
        }
        let text = self.text.trim_matches(['\n', '\r']).trim_end().to_string();
        if squash(&text).chars().count() < MIN_TEXT {
            return Err("Paste the whole test, so that it can be recognized.");
        }
        if text.chars().count() > MAX_TEXT {
            return Err("The test is longer than 4,000 characters. Paste its most telling part.");
        }
        let check = self.check.trim().chars().take(200).collect();
        Ok(Self { path, text, check })
    }

    /// The line that names the test. Without it the test is gone, however much of its body
    /// is left.
    pub fn name_line(&self) -> String {
        let lines = || self.text.lines().map(str::trim);
        lines()
            .find(|line| {
                !is_attribute(line) && !is_comment(line) && line.chars().any(char::is_alphanumeric)
            })
            .or_else(|| lines().next())
            .unwrap_or_default()
            .to_string()
    }

    pub fn is_in(&self, file: &str) -> bool {
        squash(file).contains(&squash(&self.text))
    }

    /// The attributes right above the test that are not part of the saved text. One of them
    /// can switch the test off.
    pub fn attributes_above(&self, file: &str) -> Vec<String> {
        let (all, wanted) = (squash(file), squash(&self.text));
        let Some(start) = all.find(&wanted) else {
            return Vec::new();
        };
        let mut seen = 0;
        let mut above = Vec::new();
        for line in file.lines() {
            if seen >= start {
                break;
            }
            seen += squash(line).len();
            above.push(line.trim());
        }
        above
            .into_iter()
            .rev()
            .filter(|line| !line.is_empty())
            .take_while(|line| is_attribute(line) || is_comment(line))
            .filter(|line| is_attribute(line))
            .map(String::from)
            .collect()
    }
}

fn is_attribute(line: &str) -> bool {
    line.starts_with("#[") || line.starts_with('@')
}

fn is_comment(line: &str) -> bool {
    let hash = line.starts_with('#') && !is_attribute(line);
    hash || line.starts_with("//") || line.starts_with("/*") || line.starts_with('*')
}

/// Text without its spacing, so that a new indentation is not a change.
pub fn squash(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST: &str =
        "    #[test]\n    fn cents_stay_whole() {\n        assert_eq!(total(), 3);\n    }\n";

    fn guard(path: &str, text: &str) -> LessonGuard {
        LessonGuard {
            path: path.into(),
            text: text.into(),
            check: " rust-check ".into(),
        }
    }

    #[test]
    fn a_guard_is_tidied_or_refused() {
        let checked = guard("./src/bill.rs", &format!("\n{TEST}"))
            .checked()
            .unwrap();
        assert_eq!(
            (checked.path.as_str(), checked.check.as_str()),
            ("src/bill.rs", "rust-check")
        );
        assert_eq!(checked.name_line(), "fn cents_stay_whole() {");
        let commented = format!("/**\n * Whole cents.\n */\n# Note.\n{TEST}");
        let commented = guard("x.rs", &commented);
        assert_eq!(commented.name_line(), "fn cents_stay_whole() {");
        for (path, text) in [
            ("", TEST),
            ("../x.rs", TEST),
            ("/x.rs", TEST),
            ("x.rs", "}\n}"),
        ] {
            assert!(guard(path, text).checked().is_err(), "{path} {text}");
        }
        assert!(guard("x.rs", &"long text ".repeat(500)).checked().is_err());
    }

    #[test]
    fn spacing_is_not_a_change_and_a_new_attribute_is_seen() {
        let guard = guard("x.rs", TEST);
        let file = |above: &str| {
            format!("fn a() {{}}\n\n{above}#[test]\nfn cents_stay_whole() {{\n\tassert_eq!(total(), 3);\n}}\n")
        };
        assert!(guard.is_in(&file("")));
        assert!(!guard.is_in(&file("").replace('3', "4")));
        assert!(guard.attributes_above(&file("")).is_empty());
        assert!(guard
            .attributes_above(&file("// Why it matters.\n"))
            .is_empty());
        let ignored = file("#[ignore]\n// Why it matters.\n");
        assert_eq!(guard.attributes_above(&ignored), ["#[ignore]"]);
    }
}
