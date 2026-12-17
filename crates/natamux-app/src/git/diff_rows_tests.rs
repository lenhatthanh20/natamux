//! What one side of the diff view shows (S6.2 part 2): the text, numbers, empty rows, markers
//! and words a side gets from the rows of the model.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;
use crate::git::change_rules::Side;
use crate::git::diff_model::{self as model, diff, inline_rows};

fn numbers(side: &SideRows) -> Vec<Option<u32>> {
    side.lines.iter().map(|line| line.number).collect()
}

fn statuses(side: &SideRows) -> Vec<Status> {
    side.lines.iter().map(|line| line.status).collect()
}

/// The rows of an inline diff of `old` and `new`, on the working tree's side.
fn inline(old: &str, new: &str, collapse: bool) -> (FileDiff, SideRows) {
    let diff = diff(Some(old), new, &[]);
    let rows = inline_rows(&diff.hunk_rows(), diff.new_rows(), collapse);
    let side = side_rows(&diff, &rows, true);
    (diff, side)
}

/// The rows of one side of a side by side diff of `old` and `new`.
fn beside(old: &str, new: &str, side: Side) -> (FileDiff, SideRows) {
    let diff = diff(Some(old), new, &[]);
    let rows = model::side_rows(
        &diff.hunk_rows(),
        side,
        diff.old_rows(),
        diff.new_rows(),
        false,
    );
    let shown = side_rows(&diff, &rows, side == Side::New);
    (diff, shown)
}

#[test]
fn inline_puts_the_deleted_lines_of_a_hunk_above_its_added_ones() {
    let (_, side) = inline("a\nb\nc", "a\nx\ny\nc", false);
    assert_eq!(side.text, "a\nb\nx\ny\nc");
    assert_eq!(side.line_starts, vec![0, 2, 4, 6, 8]);
    assert_eq!(
        numbers(&side),
        vec![Some(1), None, Some(2), Some(3), Some(4)]
    );
    use Status::*;
    assert_eq!(
        statuses(&side),
        vec![Unchanged, Deleted, Added, Added, Unchanged]
    );
    let hunks: Vec<_> = side.lines.iter().map(|line| line.hunk).collect();
    assert_eq!(hunks, vec![None, Some(0), Some(0), Some(0), None]);
    assert!(side.lines[1].old && !side.lines[2].old);
    assert_eq!(side.kinds, vec![Kind::Modified]);
    assert!(side.blocks.is_empty() && side.markers.is_empty());
    assert_eq!(&*side.above, &[0, 0, 0, 0, 0, 0]);
}

#[test]
fn the_shorter_side_of_a_hunk_gets_empty_rows_and_deleted_lines_no_number() {
    let (_, old) = beside("a\nb\nc", "a\nx\ny\nc", Side::Old);
    assert_eq!(old.text, "a\nb\nc");
    assert_eq!(numbers(&old), vec![Some(1), None, Some(3)]);
    assert_eq!(
        old.blocks,
        vec![Block {
            line: 2,
            rows: 1,
            kind: BlockKind::Spacer
        }]
    );
    assert_eq!(&*old.above, &[0, 0, 1, 0]);
    assert!(old.markers.is_empty());

    let (_, new) = beside("a\nb\nc", "a\nx\ny\nc", Side::New);
    assert_eq!(new.text, "a\nx\ny\nc");
    assert_eq!(numbers(&new), vec![Some(1), Some(2), Some(3), Some(4)]);
    assert!(new.blocks.is_empty() && new.markers.is_empty());
}

#[test]
fn side_by_side_has_no_marker_for_deleted_lines() {
    let (_, new) = beside("a\nb\nc", "a\nc", Side::New);
    assert_eq!(new.text, "a\nc");
    assert_eq!(new.kinds, vec![Kind::Deleted]);
    assert_eq!(
        new.blocks,
        vec![Block {
            line: 1,
            rows: 1,
            kind: BlockKind::Spacer
        }]
    );
    // The spacer row already stands where the lines were.
    assert!(new.markers.is_empty());
    // The last commit's side shows the lines: no marker there, nor inline.
    let (_, old) = beside("a\nb\nc", "a\nc", Side::Old);
    assert!(old.markers.is_empty());
    let (_, inline) = inline("a\nb\nc", "a\nc", false);
    assert_eq!(inline.text, "a\nb\nc");
    assert!(inline.markers.is_empty());
}

/// The inline rows of `diff` with every hunk's deleted lines closed, as `side_works` leaves them.
fn closed_rows(diff: &FileDiff, collapse: bool) -> Vec<Row> {
    let rows = inline_rows(&diff.hunk_rows(), diff.new_rows(), collapse);
    rows.into_iter()
        .filter(|row| !matches!(row, Row::Deleted { .. }))
        .collect()
}

/// T-0453: side by side showed a stray square under the spacer rows of a deleted-only change.
#[test]
fn only_a_closed_inline_change_of_deleted_lines_has_a_marker() {
    let (diff, new) = beside("a\nb\nc\nd", "a\nd", Side::New);
    assert!(new.markers.is_empty());
    let closed = side_rows(&diff, &closed_rows(&diff, false), true);
    assert_eq!(closed.text, "a\nd");
    assert_eq!(closed.markers, vec![(1, 0)]);
}

#[test]
fn a_gap_is_one_empty_row_above_the_next_part() {
    let text = "l0\nl1\nl2\nl3\nl4\nl5\nl6";
    let diff = diff(Some(text), text, &[]);
    let rows = [
        Row::Line {
            row: 0,
            status: Status::Unchanged,
        },
        Row::Gap { hidden: 5 },
        Row::Line {
            row: 6,
            status: Status::Unchanged,
        },
    ];
    let side = side_rows(&diff, &rows, true);
    assert_eq!(side.text, "l0\nl6");
    assert_eq!(numbers(&side), vec![Some(1), Some(7)]);
    assert_eq!(
        side.blocks,
        vec![Block {
            line: 1,
            rows: 1,
            kind: BlockKind::Gap
        }]
    );
    assert_eq!(&*side.above, &[0, 1, 0]);
}

#[test]
fn changed_words_land_on_the_lines_that_show_them() {
    let (_, side) = inline("let a = 1;\n", "let b = 1;\n", false);
    assert_eq!(side.text, "let a = 1;\nlet b = 1;\n");
    assert_eq!(
        side.words,
        vec![(4..5, Status::Deleted), (15..16, Status::Added)]
    );
    let (_, old) = beside("let a = 1;\n", "let b = 1;\n", Side::Old);
    assert_eq!(old.words, vec![(4..5, Status::Deleted)]);
    let (_, new) = beside("let a = 1;\n", "let b = 1;\n", Side::New);
    assert_eq!(new.words, vec![(4..5, Status::Added)]);
}

#[test]
fn a_side_gives_its_text_away_and_keeps_its_length() {
    let (_, mut side) = inline("a\nb", "a\nx\ny", false);
    let len = side.text.len();
    assert_eq!(side.text_len(), len);
    assert_eq!(side.take_text(), "a\nb\nx\ny");
    assert!(side.text.is_empty());
    assert_eq!(side.text_len(), len);
}

/// The markers as `side_work` found them before B-D3: a search from the top for each hunk.
fn old_markers(diff: &FileDiff, side: &SideRows) -> Vec<(usize, usize)> {
    let mut markers = Vec::new();
    let shown = &side.shown[0];
    for (index, hunk) in diff.hunk_rows().iter().enumerate() {
        let old_shows = hunk
            .old
            .clone()
            .any(|row| shown.get(row as usize).is_some_and(Option::is_some));
        if hunk.new.is_empty() && !hunk.old.is_empty() && !old_shows {
            let line = side
                .lines
                .iter()
                .position(|line| !line.old && line.row >= hunk.new.start)
                .unwrap_or(side.lines.len());
            markers.push((line, index));
        }
    }
    markers
}

#[test]
fn the_markers_equal_the_old_search_on_generated_diffs() {
    let mut found = 0;
    for (n, diff) in model::old_tests::generated_diffs().iter().enumerate() {
        let hunks = diff.hunk_rows();
        for collapse in [false, true] {
            let (old_rows, new_rows) = (diff.old_rows(), diff.new_rows());
            let rows = model::side_rows(&hunks, Side::New, old_rows, new_rows, collapse);
            let side = side_rows(diff, &rows, true);
            assert!(side.markers.is_empty(), "diff {n}, {collapse}");
            let rows = inline_rows(&hunks, new_rows, collapse);
            let side = side_rows(diff, &rows, true);
            let want = old_markers(diff, &side);
            assert_eq!(side.markers, want, "inline {n}, {collapse}");
            let side = side_rows(diff, &closed_rows(diff, collapse), true);
            let want = old_markers(diff, &side);
            assert_eq!(side.markers, want, "closed {n}, {collapse}");
            found += side.markers.len();
        }
    }
    assert!(found > 100, "{found}");
}

/// The markers as `side_work` found them before C5: a scan of all blocks for each hunk.
fn scan_all_blocks(diff: &FileDiff, side: &SideRows) -> Vec<(usize, usize)> {
    let mut markers = Vec::new();
    let shown = &side.shown[0];
    let mut line = 0;
    for (index, hunk) in diff.hunk_rows().iter().enumerate() {
        let old_shows = hunk
            .old
            .clone()
            .any(|row| shown.get(row as usize).is_some_and(Option::is_some));
        if hunk.new.is_empty() && !hunk.old.is_empty() && !old_shows {
            while side
                .lines
                .get(line)
                .is_some_and(|at| at.old || at.row < hunk.new.start)
            {
                line += 1;
            }
            let spacer = side
                .blocks
                .iter()
                .any(|block| block.line == line && block.kind == BlockKind::Spacer);
            if !spacer {
                markers.push((line, index));
            }
        }
    }
    markers
}

#[test]
fn the_markers_of_a_thousand_deleted_only_hunks_equal_the_scan_of_all_blocks() {
    let old: String = (0..2000).map(|n| format!("line {n}\n")).collect();
    let new: String = (0..2000)
        .filter(|n| n % 2 == 0)
        .map(|n| format!("line {n}\n"))
        .collect();
    let diff = diff(Some(&old), &new, &[]);
    assert_eq!(diff.hunk_rows().len(), 1000);
    for collapse in [false, true] {
        let (old_rows, new_rows) = (diff.old_rows(), diff.new_rows());
        let rows = model::side_rows(&diff.hunk_rows(), Side::New, old_rows, new_rows, collapse);
        let beside = side_rows(&diff, &rows, true);
        assert!(beside.blocks.len() >= 1000);
        assert_eq!(beside.markers, scan_all_blocks(&diff, &beside));
        let closed = side_rows(&diff, &closed_rows(&diff, collapse), true);
        assert_eq!(closed.markers.len(), 1000);
        assert_eq!(closed.markers, scan_all_blocks(&diff, &closed));
    }
}
