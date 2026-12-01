//! The line index kept per text version equals a fresh scan, and the guides from it equal the
//! full computation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;

/// The guides as the old code computed them: split all lines of the text.
fn guides_by_scan(text: &str) -> Vec<Guide> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut levels = vec![0; lines.len()];
    let mut next = 0;
    for (row, line) in lines.iter().enumerate().rev() {
        if !blank(line) {
            next = columns(line) / TAB_SIZE;
        }
        levels[row] = next;
    }
    let mut out = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    let mut last = 0;
    for (row, &level) in levels.iter().enumerate() {
        while open.len() > level {
            if let Some(start) = open.pop() {
                out.push(Guide {
                    start,
                    end: last,
                    depth: open.len(),
                });
            }
        }
        while open.len() < level {
            open.push(row);
        }
        last = row;
    }
    while let Some(start) = open.pop() {
        out.push(Guide {
            start,
            end: last,
            depth: open.len(),
        });
    }
    out
}

/// The active guides as the old code computed them: split all lines of the text.
fn active_by_scan(text: &str, guides: &[Guide], row: usize) -> Vec<usize> {
    let lines: Vec<&str> = text.split('\n').collect();
    let none = Vec::new();
    if row >= lines.len() {
        return none;
    }
    let is_blank = |at: usize| blank(lines[at]);
    let previous = |at: usize| (0..at).rev().find(|&row| !is_blank(row));
    let next = |at: usize| (at + 1..lines.len()).find(|&row| !is_blank(row));
    let opens = !is_blank(row)
        && row + 1 < lines.len()
        && !is_blank(row + 1)
        && columns(lines[row + 1]) > columns(lines[row]);
    let (target, from) = if opens {
        if row == 0 {
            return none;
        }
        (columns(lines[row + 1]), row + 1)
    } else if is_blank(row) {
        match (previous(row), next(row)) {
            (Some(above), Some(below)) => (columns(lines[above]).max(columns(lines[below])), row),
            _ => (0, row),
        }
    } else {
        (columns(lines[row]), row)
    };
    if target == 0 {
        return none;
    }
    let inside = |at: usize| is_blank(at) || columns(lines[at]) >= target;
    let mut start = from;
    while start > 0 && inside(start - 1) {
        start -= 1;
    }
    let mut end = from;
    while end + 1 < lines.len() && inside(end + 1) {
        end += 1;
    }
    while end > start && is_blank(end) {
        end -= 1;
    }
    let Some(opener) = previous(start).filter(|_| start > 0) else {
        return none;
    };
    let indent = columns(lines[opener]);
    guides
        .iter()
        .enumerate()
        .filter(|(_, guide)| {
            guide.depth * TAB_SIZE == indent && guide.start >= start && guide.end <= end
        })
        .map(|(index, _)| index)
        .collect()
}

#[test]
fn the_index_finds_rows_points_and_line_bytes() {
    let text = "a\nbc\n\nd";
    let lines = LineIndex::new(text, 1);
    assert_eq!(lines.rows(), 4);
    assert_eq!(lines.row_of(0), 0);
    assert_eq!(lines.row_of(2), 1);
    assert_eq!(lines.row_of(5), 2);
    assert_eq!(lines.row_of(7), 3);
    assert_eq!(lines.point(3), Point::new(1, 1));
    assert_eq!(lines.line_bytes(text, &(1..2)), 2..5);
    assert_eq!(lines.line_bytes(text, &(0..0)), 0..0);
    assert_eq!(lines.line_bytes(text, &(1..10)), 2..7);
    assert_eq!(lines.line_bytes(text, &(5..6)), 7..7);
}

/// A small generator, so the test needs no crate and gives the same edits on each run.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self, below: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize % below
    }
}

#[test]
fn the_index_and_guides_after_random_edits_equal_a_fresh_build() {
    let pieces = [
        "a",
        "  ",
        "\n",
        "\n    b",
        "\t",
        "\u{1ec7}",
        "{\n  x\n}",
        "",
    ];
    let mut rng = Lcg(7);
    let mut text = String::from("def a():\n    b = 1\n\n    c = 2\nd\n");
    let mut index = LineIndex::new(&text, 0);
    for version in 1..400u64 {
        let mut start = rng.next(text.len() + 1);
        while !text.is_char_boundary(start) {
            start -= 1;
        }
        let mut end = (start + rng.next(6)).min(text.len());
        while !text.is_char_boundary(end) {
            end += 1;
        }
        let put = pieces[rng.next(pieces.len())];
        text.replace_range(start..end, put);
        let splice = Splice {
            start,
            removed: end - start,
            inserted: put.len(),
        };
        assert!(index.apply(&splice, &text, version), "{version}");
        let fresh = LineIndex::new(&text, version);
        assert_eq!(index, fresh, "edit {version}: {start}..{end} {put:?}");
        let (guides, scanned) = (index.guides(), guides_by_scan(&text));
        assert_eq!(guides, scanned, "edit {version}");
        for row in 0..fresh.rows() {
            assert_eq!(
                index.active_guides(&guides, row),
                active_by_scan(&text, &scanned, row),
                "edit {version}: row {row}"
            );
        }
    }
}
