//! Whether the lines that a pull request wrote are still in a file.

pub enum Content {
    Text(String),
    Missing,
    Unreadable,
}

/// What a pull request did to one file.
pub enum Fix {
    /// The file is gone.
    Removed,
    Lines(Lines),
}

impl Fix {
    /// None when that can't be told.
    pub fn is_in(&self, content: &Content) -> Option<bool> {
        match (self, content) {
            (_, Content::Unreadable) => None,
            (Self::Removed, content) => Some(matches!(content, Content::Missing)),
            (Self::Lines(_), Content::Missing) => Some(false),
            (Self::Lines(lines), Content::Text(text)) => Some(lines.are_in(text)),
        }
    }
}

pub struct Lines {
    /// The file right after the merge.
    merged: String,
    /// The lines of it that the fix wrote.
    added: Vec<usize>,
    /// Lines that the fix took out and put nothing in place of.
    removed: Vec<Vec<String>>,
}

impl Lines {
    /// The line numbers in a patch can be off, because the branch may have moved on before the
    /// merge. So look for its lines in the file. None when they are not there.
    pub fn find(patch: &str, merged: String) -> Option<Self> {
        let file: Vec<&str> = merged.lines().map(str::trim_end).collect();
        let (mut added, mut removed) = (Vec::new(), Vec::new());
        for hunk in patch
            .split("\n@@ ")
            .map(|hunk| hunk.trim_start_matches("@@ "))
        {
            let (head, body) = hunk.split_once('\n')?;
            let start: usize = head
                .split_once('+')?
                .1
                .split([',', ' '])
                .next()?
                .parse()
                .ok()?;
            let mut after = Vec::new();
            let mut taken = Vec::new();
            for line in body.lines() {
                match line.split_at_checked(1) {
                    Some(("+", text)) => after.push((true, text.trim_end())),
                    Some(("-", text)) => taken.push(text.trim_end().to_string()),
                    Some(("\\", _)) => {}
                    Some((_, text)) => after.push((false, text.trim_end())),
                    None => after.push((false, "")),
                }
            }
            let at = (0..=file.len().checked_sub(after.len())?)
                .filter(|at| after.iter().zip(&file[*at..]).all(|((_, a), b)| a == b))
                .min_by_key(|at| at.abs_diff(start.saturating_sub(1)))?;
            let before = added.len();
            added.extend(
                after
                    .iter()
                    .enumerate()
                    .filter(|(_, (new, text))| *new && !text.is_empty())
                    .map(|(line, _)| at + line),
            );
            if added.len() == before && taken.iter().any(|line| !line.is_empty()) {
                removed.push(taken);
            }
        }
        (!added.is_empty() || !removed.is_empty()).then_some(Self {
            added,
            removed,
            merged,
        })
    }

    fn are_in(&self, now: &str) -> bool {
        let old: Vec<&str> = self.merged.lines().map(str::trim_end).collect();
        let new: Vec<&str> = now.lines().map(str::trim_end).collect();
        let (mut kept, mut inserted) = (vec![false; old.len()], Vec::new());
        for part in similar::capture_diff_slices(similar::Algorithm::Myers, &old, &new) {
            if part.tag() == similar::DiffTag::Equal {
                kept[part.old_range()].fill(true);
            } else {
                inserted.push(&new[part.new_range()]);
            }
        }
        self.added.iter().all(|line| kept[*line])
            && !self.removed.iter().any(|gone| {
                inserted
                    .iter()
                    .any(|lines| lines.windows(gone.len()).any(|some| some == gone))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATCH: &str = "@@ -2,3 +2,3 @@ fn top()\n b\n-old\n+new\n c";

    fn lines(patch: &str, merged: &str) -> Lines {
        Lines::find(patch, merged.into()).unwrap()
    }

    #[test]
    fn the_fix_is_followed_while_the_rest_of_the_file_changes() {
        // The branch had moved on before the merge, so the patch's line numbers are off.
        let fix = lines(PATCH, "x\ny\nz\na\nb\nnew\nc\nd\n");
        assert_eq!(fix.added, [5]);
        assert!(fix.are_in("a\nb\r\nnew\r\nc\r\n"));
        assert!(fix.are_in("start\nnew\nend"));
        assert!(!fix.are_in("a\nb\nnewer\nc\nd\n"));
        assert!(!fix.are_in("a\nb\nold\nc\nd\n"));
        assert!(!fix.are_in(""));
        assert!(Lines::find(PATCH, "a\nb\nother\nc\n".into()).is_none());
        assert!(Lines::find(PATCH, "a".into()).is_none());
    }

    #[test]
    fn a_line_that_was_only_removed_must_not_come_back() {
        let fix = lines("@@ -1,3 +1,2 @@\n a\n-bad\n b", "a\nb\nbad\n");
        assert!(fix.are_in("a\nb\nbad\nmore\n"));
        assert!(!fix.are_in("a\nbad\nb\nbad\n"));
        assert_eq!(Fix::Removed.is_in(&Content::Missing), Some(true));
        assert_eq!(Fix::Removed.is_in(&Content::Text("x".into())), Some(false));
        assert_eq!(Fix::Removed.is_in(&Content::Unreadable), None);
    }

    #[test]
    fn several_places_must_all_stay() {
        let patch = "@@ -1,2 +1,3 @@\n a\n+one\n b\n@@ -9,1 +10,2 @@ x\n c\n+two\n\\ No newline at end of file";
        let fix = lines(patch, "a\none\nb\nc\ntwo");
        assert_eq!(fix.added, [1, 4]);
        assert!(fix.are_in("a\none\nb\nextra\nc\ntwo\n"));
        assert!(!fix.are_in("a\none\nb\nc\n"));
    }
}
