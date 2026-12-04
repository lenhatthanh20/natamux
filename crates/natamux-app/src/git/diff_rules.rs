//! Rules of the diff view that do not need the editor: a hunk of the buffer diff as a
//! `LineChange`, the empty rows that keep the two sides of a side by side diff level, and the
//! width rules of the Changes tab (`ChangesPanel.tsx`).

use std::cmp::Ordering;
use std::ops::Range;

use super::change_rules::{LineChange, Side};

/// `WIDE_FROM`: the file panel sits beside the diff from this main width; below, a picker.
pub const WIDE_FROM: f32 = 720.;
/// `SIDE_BY_SIDE_FROM`: the diff column needs this width for two sides.
pub const SIDE_BY_SIDE_FROM: f32 = 720.;
/// `FULL_LABELS_FROM`: the layout toggle shows its labels from this main width.
pub const FULL_LABELS_FROM: f32 = 960.;
/// The per-file `+A −R` shows from this file panel width (15rem).
pub const COUNTS_FROM: f32 = 240.;
pub const NEEDS_WIDER: &str = "Needs a wider window";

/// One hunk, as rows of both sides: 0-based, the end not included. An empty range is a hunk
/// with no lines on that side; it sits before the row at its start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HunkRows {
    pub old: Range<u32>,
    pub new: Range<u32>,
}

/// The row of the working tree (0-based) nearest to row `old_row` of the last commit: the same
/// line when it is unchanged, else the first row of its change.
pub fn new_row_for_old(hunks: &[HunkRows], old_row: u32) -> u32 {
    let mut shift: i64 = 0;
    for hunk in hunks {
        if old_row < hunk.old.start {
            break;
        }
        if old_row < hunk.old.end {
            return hunk.new.start;
        }
        shift += i64::from(hunk.new.end - hunk.new.start);
        shift -= i64::from(hunk.old.end - hunk.old.start);
    }
    (i64::from(old_row) + shift).max(0) as u32
}

/// Monaco's shape of a change: 1-based lines, and an end of 0 with the line it follows as the
/// start when a side has no lines.
pub fn line_change(hunk: &HunkRows) -> LineChange {
    let side = |rows: &Range<u32>| -> (u32, u32) {
        if rows.is_empty() {
            (rows.start, 0)
        } else {
            (rows.start + 1, rows.end)
        }
    };
    let (original_start, original_end) = side(&hunk.old);
    let (modified_start, modified_end) = side(&hunk.new);
    LineChange {
        original_start,
        original_end,
        modified_start,
        modified_end,
    }
}

/// Empty rows to add on one side, above `before_row` of that side (or below its last row when
/// `before_row` is past the end), so the rows after a hunk line up on both sides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spacer {
    pub side: Side,
    pub before_row: u32,
    pub rows: u32,
}

/// The spacers of a side by side diff: the shorter side of each hunk gets the difference.
pub fn spacers(hunks: &[HunkRows]) -> Vec<Spacer> {
    hunks
        .iter()
        .filter_map(|hunk| {
            let old = hunk.old.end - hunk.old.start;
            let new = hunk.new.end - hunk.new.start;
            if old < new {
                Some(Spacer {
                    side: Side::Old,
                    before_row: hunk.old.end,
                    rows: new - old,
                })
            } else if new < old {
                Some(Spacer {
                    side: Side::New,
                    before_row: hunk.new.end,
                    rows: old - new,
                })
            } else {
                None
            }
        })
        .collect()
}

/// Empty rows at the end of the side whose rows after the last hunk are fewer: a text with a final
/// line break has one more (empty) last row than a text without. `old_rows` and `new_rows` count
/// all rows of each side.
pub fn end_spacer(hunks: &[HunkRows], old_rows: u32, new_rows: u32) -> Option<Spacer> {
    let (old_end, new_end) = hunks
        .last()
        .map_or((0, 0), |hunk| (hunk.old.end, hunk.new.end));
    let old_tail = old_rows.saturating_sub(old_end);
    let new_tail = new_rows.saturating_sub(new_end);
    match old_tail.cmp(&new_tail) {
        Ordering::Less => Some(Spacer {
            side: Side::Old,
            before_row: old_rows,
            rows: new_tail - old_tail,
        }),
        Ordering::Greater => Some(Spacer {
            side: Side::New,
            before_row: new_rows,
            rows: old_tail - new_tail,
        }),
        Ordering::Equal => None,
    }
}

/// The working tree's text with one hunk's lines put back to the last commit's lines (T-0314).
/// Each line keeps its own ending, so CRLF and a missing final line break stay as they were.
pub fn revert_hunk(original: &str, modified: &str, hunk: &HunkRows) -> String {
    let old = raw_lines(original);
    let new = raw_lines(modified);
    let rows = |lines: &[&str], range: Range<u32>| -> String {
        let end = (range.end as usize).min(lines.len());
        let start = (range.start as usize).min(end);
        lines.get(start..end).unwrap_or_default().concat()
    };
    let total = new.len() as u32;
    [
        rows(&new, 0..hunk.new.start),
        rows(&old, hunk.old.clone()),
        rows(&new, hunk.new.end.max(hunk.new.start)..total),
    ]
    .concat()
}

/// The lines of `text`, each with its own ending, split where `normalize` breaks lines: at
/// `\r\n`, a lone `\r` and `\n`.
fn raw_lines(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let (mut lines, mut start, mut at) = (Vec::new(), 0, 0);
    while at < bytes.len() {
        let end = match bytes.get(at) {
            Some(b'\n') => at + 1,
            Some(b'\r') if bytes.get(at + 1) == Some(&b'\n') => at + 2,
            Some(b'\r') => at + 1,
            _ => {
                at += 1;
                continue;
            }
        };
        lines.extend(text.get(start..end));
        (start, at) = (end, end);
    }
    lines.extend(text.get(start..).filter(|rest| !rest.is_empty()));
    lines
}

/// The hunk whose rows on `side` start at `row`, else the one that holds it.
pub fn hunk_at(hunks: &[HunkRows], side: Side, row: u32) -> Option<usize> {
    let rows = |hunk: &HunkRows| match side {
        Side::Old => hunk.old.clone(),
        Side::New => hunk.new.clone(),
    };
    hunks
        .iter()
        .position(|hunk| rows(hunk).start == row)
        .or_else(|| hunks.iter().position(|hunk| rows(hunk).contains(&row)))
}

/// Side by side is on when the user wants it and the diff column has room; the stored choice
/// stays either way. `Some(reason)` when it is off for want of room.
pub fn side_by_side(wanted: bool, diff_width: f32) -> (bool, Option<&'static str>) {
    if diff_width < SIDE_BY_SIDE_FROM {
        (false, Some(NEEDS_WIDER))
    } else {
        (wanted, None)
    }
}

/// The file panel width: the stored one, but the diff keeps at least half of main.
pub fn files_width(stored: u32, main_width: f32) -> f32 {
    (stored as f32).min((main_width / 2.).max(200.))
}

/// What a new `show` of the diff does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffRefresh {
    /// Nothing changed.
    Keep,
    /// A newer read of the same file: the texts change inside the editors, so the cursor, the
    /// selection and the scroll stay.
    Update,
    /// Another file, or other options: new editors.
    Rebuild,
}

pub fn diff_refresh(same_file: bool, same_read: bool, same_options: bool) -> DiffRefresh {
    match (same_file, same_read, same_options) {
        (true, true, true) => DiffRefresh::Keep,
        (true, false, true) => DiffRefresh::Update,
        _ => DiffRefresh::Rebuild,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hunk(old: Range<u32>, new: Range<u32>) -> HunkRows {
        HunkRows { old, new }
    }

    /// T-0402: Open in editor from a line of the last commit.
    #[test]
    fn an_old_row_maps_to_the_nearest_row_of_the_working_tree() {
        // Two lines added before row 2, rows 10 to 12 became one row, row 20 deleted.
        let hunks = [hunk(2..2, 2..4), hunk(10..12, 12..13), hunk(20..21, 21..21)];
        assert_eq!(new_row_for_old(&hunks, 0), 0);
        assert_eq!(new_row_for_old(&hunks, 2), 4);
        assert_eq!(new_row_for_old(&hunks, 10), 12);
        assert_eq!(new_row_for_old(&hunks, 11), 12);
        assert_eq!(new_row_for_old(&hunks, 12), 13);
        assert_eq!(new_row_for_old(&hunks, 20), 21);
        assert_eq!(new_row_for_old(&hunks, 21), 21);
        assert_eq!(new_row_for_old(&[], 7), 7);
    }

    #[test]
    fn a_changed_line_covers_one_line_on_each_side() {
        let change = line_change(&hunk(3..4, 3..5));
        assert_eq!(
            change,
            LineChange {
                original_start: 4,
                original_end: 4,
                modified_start: 4,
                modified_end: 5,
            }
        );
    }

    #[test]
    fn an_added_block_has_no_old_lines_and_follows_its_old_line() {
        let change = line_change(&hunk(2..2, 2..3));
        assert_eq!((change.original_start, change.original_end), (2, 0));
        assert_eq!((change.modified_start, change.modified_end), (3, 3));
    }

    #[test]
    fn a_deletion_at_the_top_follows_line_0() {
        let change = line_change(&hunk(0..2, 0..0));
        assert_eq!((change.modified_start, change.modified_end), (0, 0));
        assert_eq!((change.original_start, change.original_end), (1, 2));
    }

    #[test]
    fn the_shorter_side_of_a_hunk_gets_the_empty_rows() {
        let hunks = [
            hunk(2..2, 2..3),
            hunk(4..5, 5..7),
            hunk(8..10, 10..11),
            hunk(12..13, 13..14),
        ];
        assert_eq!(
            spacers(&hunks),
            [
                Spacer {
                    side: Side::Old,
                    before_row: 2,
                    rows: 1,
                },
                Spacer {
                    side: Side::Old,
                    before_row: 5,
                    rows: 1,
                },
                Spacer {
                    side: Side::New,
                    before_row: 11,
                    rows: 1,
                },
            ]
        );
    }

    #[test]
    fn an_end_of_file_hunk_gets_its_empty_rows_on_the_shorter_side() {
        // T-0230: lines deleted at the end, lines added at the end, and the last line changed
        // when the final line break was dropped.
        let deleted = spacers(&[hunk(280..427, 280..280)]);
        let added = spacers(&[hunk(280..280, 280..427)]);
        let last_changed = spacers(&[hunk(279..427, 279..280)]);
        assert_eq!(
            deleted,
            [Spacer {
                side: Side::New,
                before_row: 280,
                rows: 147,
            }]
        );
        assert_eq!(
            added,
            [Spacer {
                side: Side::Old,
                before_row: 280,
                rows: 147,
            }]
        );
        assert_eq!(
            last_changed,
            [Spacer {
                side: Side::New,
                before_row: 280,
                rows: 147,
            }]
        );
    }

    #[test]
    fn the_side_with_fewer_rows_after_the_last_hunk_gets_one_at_the_end() {
        // Only the old text has a final line break, so only it has an empty last row.
        let hunks = [hunk(277..427, 277..280)];
        assert_eq!(
            end_spacer(&hunks, 428, 280),
            Some(Spacer {
                side: Side::New,
                before_row: 280,
                rows: 1,
            })
        );
        assert_eq!(
            end_spacer(&hunks, 427, 281),
            Some(Spacer {
                side: Side::Old,
                before_row: 427,
                rows: 1,
            })
        );
        assert_eq!(end_spacer(&hunks, 428, 281), None);
        assert_eq!(end_spacer(&[], 100, 100), None);
    }

    #[test]
    fn reverting_a_changed_hunk_puts_the_old_lines_back_in_place() {
        let original = "a\nold 1\nold 2\nb\n";
        let modified = "a\nnew\nb\n";
        assert_eq!(revert_hunk(original, modified, &hunk(1..3, 1..2)), original);
    }

    #[test]
    fn reverting_an_added_or_a_deleted_block_removes_or_restores_it() {
        let original = "a\nb\nc\n";
        let added = "a\nnew 1\nnew 2\nb\nc\n";
        let deleted = "a\nc\n";
        assert_eq!(revert_hunk(original, added, &hunk(1..1, 1..3)), original);
        assert_eq!(revert_hunk(original, deleted, &hunk(1..2, 1..1)), original);
    }

    #[test]
    fn reverting_at_the_top_keeps_the_rest() {
        let original = "first\nb\nc\n";
        let modified = "b\nc\n";
        assert_eq!(revert_hunk(original, modified, &hunk(0..1, 0..0)), original);
    }

    #[test]
    fn reverting_at_the_end_keeps_the_old_final_line_break() {
        // The old text has no final line break; the new one added lines and one.
        let original = "a\nb";
        let modified = "a\nb\nc\n";
        assert_eq!(revert_hunk(original, modified, &hunk(1..2, 1..4)), original);
        // The new text dropped the final line break.
        assert_eq!(revert_hunk("a\nb\n", "a\nb", &hunk(1..2, 1..2)), "a\nb\n");
    }

    #[test]
    fn reverting_keeps_crlf_line_endings() {
        let original = "a\r\nold\r\nb\r\n";
        let modified = "a\r\nnew\r\nb\r\n";
        assert_eq!(revert_hunk(original, modified, &hunk(1..2, 1..2)), original);
    }

    #[test]
    fn reverting_keeps_lines_after_a_lone_cr() {
        let original = "a\rb\nc\n";
        let modified = "a\rb\nNEW\nc\n";
        let d = crate::git::diff_model::diff(Some(original), modified, &[]);
        assert_eq!(revert_hunk(original, modified, &d.hunk_rows()[0]), original);
        assert_eq!(raw_lines("a\rb\r\nc"), ["a\r", "b\r\n", "c"]);
    }

    #[test]
    fn reverting_one_of_two_hunks_leaves_the_other() {
        let original = "a\nold\nb\nc\nold 2\n";
        let modified = "a\nnew\nb\nc\nnew 2\n";
        assert_eq!(
            revert_hunk(original, modified, &hunk(4..5, 4..5)),
            "a\nnew\nb\nc\nold 2\n"
        );
    }

    #[test]
    fn rows_past_the_end_do_not_panic() {
        assert_eq!(revert_hunk("a\n", "a\n", &hunk(5..9, 7..9)), "a\n");
    }

    #[test]
    fn finds_the_hunk_that_starts_at_a_row_before_the_one_that_holds_it() {
        let hunks = [hunk(2..2, 2..4), hunk(5..8, 7..7)];
        assert_eq!(hunk_at(&hunks, Side::New, 2), Some(0));
        assert_eq!(hunk_at(&hunks, Side::New, 3), Some(0));
        assert_eq!(hunk_at(&hunks, Side::New, 7), Some(1));
        assert_eq!(hunk_at(&hunks, Side::Old, 2), Some(0));
        assert_eq!(hunk_at(&hunks, Side::Old, 6), Some(1));
        assert_eq!(hunk_at(&hunks, Side::Old, 9), None);
    }

    #[test]
    fn side_by_side_needs_a_wide_diff_column_and_keeps_the_choice() {
        assert_eq!(side_by_side(true, 719.), (false, Some(NEEDS_WIDER)));
        assert_eq!(side_by_side(false, 719.), (false, Some(NEEDS_WIDER)));
        assert_eq!(side_by_side(true, 720.), (true, None));
        assert_eq!(side_by_side(false, 900.), (false, None));
    }

    #[test]
    fn the_file_panel_leaves_the_diff_at_least_half() {
        assert_eq!(files_width(260, 1200.), 260.);
        assert_eq!(files_width(420, 760.), 380.);
        assert_eq!(files_width(260, 300.), 200.);
    }

    #[test]
    fn a_newer_read_of_the_same_file_updates_the_editors_in_place() {
        // Regression (T-0150): a changed read made new editors, so the cursor was lost.
        assert_eq!(diff_refresh(true, false, true), DiffRefresh::Update);
        assert_eq!(diff_refresh(true, true, true), DiffRefresh::Keep);
    }

    #[test]
    fn another_file_or_other_options_build_new_editors() {
        assert_eq!(diff_refresh(false, false, true), DiffRefresh::Rebuild);
        assert_eq!(diff_refresh(false, true, true), DiffRefresh::Rebuild);
        assert_eq!(diff_refresh(true, true, false), DiffRefresh::Rebuild);
        assert_eq!(diff_refresh(true, false, false), DiffRefresh::Rebuild);
    }
}
