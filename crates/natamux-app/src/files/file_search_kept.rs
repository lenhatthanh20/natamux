//! The dismissed rows of Find in Files across a new answer for the same query. A row is known
//! by its path and line number, and the same search runs again when the worktree changes: a
//! line number of the old answer can be another match in the new one.

use std::collections::BTreeSet;

use natamux_proto::workspaces::search::{FileMatches, SearchAnswer};

use super::file_search_rules::LineKey;

fn file_of<'a>(answer: &'a SearchAnswer, path: &str) -> Option<&'a FileMatches> {
    answer.files.iter().find(|file| file.path == path)
}

/// The dismissed rows in `new`. A file with the same version keeps its rows. In a changed file
/// a row follows its line: the nearest line with the same text that no other row took. A line
/// that is gone is no longer dismissed.
pub fn carry_dismissed(
    old: &SearchAnswer,
    new: &SearchAnswer,
    dismissed: &BTreeSet<LineKey>,
) -> BTreeSet<LineKey> {
    let mut kept = BTreeSet::new();
    for (path, line) in dismissed {
        let (Some(was), Some(now)) = (file_of(old, path), file_of(new, path)) else {
            continue;
        };
        if was.version == now.version {
            kept.insert((path.clone(), *line));
            continue;
        }
        let Some(text) = was.matches.iter().find(|found| found.line == *line) else {
            continue;
        };
        let moved = now
            .matches
            .iter()
            .filter(|found| found.line_text == text.line_text)
            .filter(|found| !kept.contains(&(path.clone(), found.line)))
            .min_by_key(|found| found.line.abs_diff(*line));
        if let Some(found) = moved {
            kept.insert((path.clone(), found.line));
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use natamux_proto::workspaces::search::LineMatch;

    use super::*;

    fn answer(version: &str, lines: &[(u32, &str)]) -> SearchAnswer {
        let matches = lines.iter().map(|(line, text)| LineMatch {
            line: *line,
            column: 1,
            start: 0,
            end: 0,
            line_start: 0,
            line_text: (*text).to_owned(),
            ranges: Vec::new(),
            starts: Vec::new(),
        });
        SearchAnswer {
            files: vec![FileMatches {
                path: "a.rs".into(),
                version: version.into(),
                matches: matches.collect(),
                match_count: 0,
            }],
            match_count: 0,
            file_count: 1,
            truncated: None,
        }
    }

    fn keys(lines: &[u32]) -> BTreeSet<LineKey> {
        lines
            .iter()
            .map(|line| ("a.rs".to_owned(), *line))
            .collect()
    }

    /// T-0441: two lines were added above a dismissed row, the search ran again, and Replace All
    /// replaced the dismissed match and kept the one that took its line number.
    #[test]
    fn a_dismissed_row_follows_its_line_in_a_changed_file() {
        let old = answer("v1", &[(5, "foo(1)"), (10, "foo(2)")]);
        let new = answer("v2", &[(7, "foo(1)"), (10, "foo(3)"), (12, "foo(2)")]);
        assert_eq!(carry_dismissed(&old, &new, &keys(&[10])), keys(&[12]));
    }

    #[test]
    fn an_unchanged_file_keeps_its_rows_and_a_line_that_is_gone_is_dropped() {
        let old = answer("v1", &[(5, "foo(1)"), (10, "foo(2)")]);
        assert_eq!(carry_dismissed(&old, &old, &keys(&[5, 10])), keys(&[5, 10]));
        let new = answer("v2", &[(5, "foo(9)")]);
        assert_eq!(carry_dismissed(&old, &new, &keys(&[5])), keys(&[]));
    }

    #[test]
    fn equal_lines_each_take_their_own_row() {
        let old = answer("v1", &[(1, "foo()"), (2, "foo()")]);
        let new = answer("v2", &[(3, "foo()"), (4, "foo()")]);
        assert_eq!(carry_dismissed(&old, &new, &keys(&[1, 2])), keys(&[3, 4]));
    }
}
