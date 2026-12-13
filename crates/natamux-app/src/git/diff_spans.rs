//! Where a change of a diff side is, for its buttons: found among the lines near the view, not by
//! a search of every line on each frame of a 100,000-line diff.

use std::ops::Range;

use crate::git::diff_model::Status;
use crate::git::diff_rows::SideLine;

/// The run of changed lines of `hunk` that has a line in `near`: its first and last line, and
/// the file and row of the first. A hunk has one run on a side; a run with no line near the view
/// is not in view, and has no buttons.
pub(in crate::git) fn hunk_span(
    lines: &[SideLine],
    hunk: usize,
    near: Range<usize>,
) -> Option<(usize, usize, bool, u32)> {
    let changed = |at: usize| {
        lines
            .get(at)
            .is_some_and(|line| line.hunk == Some(hunk) && line.status != Status::Unchanged)
    };
    let found = near.clone().find(|&at| changed(at))?;
    let mut first = found;
    while first > 0 && changed(first - 1) {
        first -= 1;
    }
    let mut last = found;
    while changed(last + 1) {
        last += 1;
    }
    let line = lines.get(first)?;
    Some((first, last, line.old, line.row))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use crate::git::change_rules::Side;
    use crate::git::diff_model::{inline_rows, old_tests, side_rows};
    use crate::git::diff_rows;

    /// The span as `hunk_buttons` found it before: a search from the top.
    fn old_span(lines: &[SideLine], hunk: usize) -> Option<(usize, usize, bool, u32)> {
        let changed =
            |line: &&SideLine| line.hunk == Some(hunk) && line.status != Status::Unchanged;
        let first = lines.iter().position(|line| changed(&line))?;
        let count = lines[first..]
            .iter()
            .take_while(|line| changed(line))
            .count();
        let line = lines[first];
        Some((first, first + count - 1, line.old, line.row))
    }

    #[test]
    fn a_span_near_the_view_equals_the_old_search_on_generated_diffs() {
        let mut checked = 0;
        for diff in old_tests::generated_diffs() {
            let hunks = diff.hunk_rows();
            let (old_rows, new_rows) = (diff.old_rows(), diff.new_rows());
            let all_rows = [
                (
                    side_rows(&hunks, Side::Old, old_rows, new_rows, true),
                    false,
                ),
                (
                    side_rows(&hunks, Side::New, old_rows, new_rows, false),
                    true,
                ),
                (inline_rows(&hunks, new_rows, true), true),
            ];
            for (rows, new_side) in all_rows {
                let lines = diff_rows::side_rows(&diff, &rows, new_side).lines;
                for hunk in 0..hunks.len() {
                    let old = old_span(&lines, hunk);
                    for start in (0..lines.len()).step_by(7) {
                        let near = start..(start + 12).min(lines.len());
                        let touches = old.is_some_and(|(first, last, _, _)| {
                            first < near.end && last >= near.start
                        });
                        let want = if touches { old } else { None };
                        assert_eq!(hunk_span(&lines, hunk, near.clone()), want, "{near:?}");
                        checked += usize::from(touches);
                    }
                }
            }
        }
        assert!(checked > 1000, "{checked}");
    }
}
