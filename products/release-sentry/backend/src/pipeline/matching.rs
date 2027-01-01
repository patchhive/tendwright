//! When a label or a changelog means what it seems to say.

/// Words that turn the next one around, as in `non-critical` and `not a blocker`.
const NEGATIONS: [&str; 4] = ["non", "not", "no", "never"];

/// Whether an issue label is the blocker label, or has it as whole words: `critical` is in
/// `severity: critical` and not in `non-critical`. Case, spaces and punctuation don't count.
pub(super) fn label_means(label: &str, blocker: &str) -> bool {
    let (label, blocker) = (label.to_lowercase(), blocker.to_lowercase());
    if label.trim() == blocker.trim() {
        return true;
    }
    let (label, blocker) = (words(&label), words(&blocker));
    let Some((last, first)) = blocker.split_last() else {
        return false;
    };
    (0..label.len()).any(|start| {
        let Some(part) = label.get(start..start + blocker.len()) else {
            return false;
        };
        let found = part.starts_with(first)
            && part.last().is_some_and(|word| {
                word == last || word.strip_suffix('s').is_some_and(|word| word == *last)
            });
        let mut before = label[..start].iter().rev();
        let before = before.find(|word| !["a", "an"].contains(word));
        found && !before.is_some_and(|word| NEGATIONS.contains(word))
    })
}

fn words(text: &str) -> Vec<&str> {
    text.split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect()
}

/// Whether the text names this version or tag, and not only a longer one: `1.2.10`, `11.2.1`
/// and `1.2.1-rc.1` are not `1.2.1`, and `v1.2.1` is.
pub(super) fn mentions_version(text: &str, version: &str) -> bool {
    let is_number = version.starts_with(|first: char| first.is_ascii_digit());
    text.match_indices(version).any(|(start, _)| {
        let mut before = text[..start].chars().rev();
        let mut after = text[start + version.len()..].chars();
        let goes_on_before = match before.next() {
            Some('.') => before.next().is_some_and(char::is_alphanumeric),
            Some(character) if is_number => character.is_numeric(),
            Some(character) => character.is_alphanumeric(),
            None => false,
        };
        let goes_on_after = match after.next() {
            Some('.' | '-' | '+' | '_') => after.next().is_some_and(char::is_alphanumeric),
            Some(character) => character.is_alphanumeric(),
            None => false,
        };
        !goes_on_before && !goes_on_after
    })
}

#[cfg(test)]
mod tests {
    use super::{label_means, mentions_version};

    #[test]
    fn a_blocker_label_matches_whole_words() {
        for (label, blocker, expected) in [
            ("critical", "critical", true),
            ("Severity: Critical", "critical", true),
            ("priority/critical-urgent", "critical", true),
            ("release blocker", "release-blocker", true),
            ("Blockers", "blocker", true),
            ("🔥", "🔥", true),
            ("non-critical", "non-critical", true),
            ("non-critical", "critical", false),
            ("severity: not critical", "critical", false),
            ("not-a-blocker", "blocker", false),
            ("noncritical", "critical", false),
            ("hypercritical", "critical", false),
            ("blocked", "blocker", false),
            ("blocker", "release-blocker", false),
            ("release", "release-blocker", false),
            ("🎉", "🔥", false),
        ] {
            assert_eq!(label_means(label, blocker), expected, "{label}, {blocker}");
        }
    }

    #[test]
    fn a_longer_version_is_another_version() {
        for (text, version, expected) in [
            ("## 1.2.1", "1.2.1", true),
            ("## [1.2.1] - 2027-01-01", "1.2.1", true),
            ("## v1.2.1", "1.2.1", true),
            ("Now at 1.2.1.", "1.2.1", true),
            ("compare/v1.2.0...v1.2.1", "v1.2.0", true),
            ("compare/1.2.0...1.2.1", "1.2.1", true),
            ("1.2.10, then 1.2.1", "1.2.1", true),
            ("## 1.2.10", "1.2.1", false),
            ("## v1.2.10", "v1.2.1", false),
            ("## 11.2.1", "1.2.1", false),
            ("## 0.1.2.1", "1.2.1", false),
            ("## 1.2.1.4", "1.2.1", false),
            ("## 1.2.1-rc.1", "1.2.1", false),
            ("## 1.2.1rc1", "1.2.1", false),
            ("release-70", "release-7", false),
            ("", "1.2.1", false),
        ] {
            assert_eq!(
                mentions_version(text, version),
                expected,
                "{text}, {version}"
            );
        }
    }
}
