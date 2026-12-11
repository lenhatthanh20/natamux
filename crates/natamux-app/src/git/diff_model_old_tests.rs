//! B-D3: `side_rows` walks the spacers with one cursor. The walk it had before (a search of every
//! spacer for each row) stays here, and both must give the same rows on generated diffs. The
//! generated diffs are shared with the other tests of the large diff (B-D4).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;

/// A small fixed random source, so a failure repeats.
struct Lcg(u64);

impl Lcg {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % n.max(1)
    }
}

/// Diffs of 300 lines with many hunks of unequal size: added, changed and deleted blocks. Odd
/// seeds delete long blocks (a deletion-heavy diff); a third of them lose the last line break.
pub(crate) fn generated_diffs() -> Vec<FileDiff> {
    (0..30u64)
        .map(|seed| {
            let mut rng = Lcg(seed * 7_919 + 1);
            let line = |i: usize, rng: &mut Lcg| format!("line {i} {}", rng.below(5));
            let old: Vec<String> = (0..300).map(|i| line(i, &mut rng)).collect();
            let longest = if seed % 2 == 0 { 3 } else { 30 };
            let mut new = Vec::new();
            let mut at = 0;
            while let Some(kept) = old.get(at) {
                match rng.below(10) {
                    0 => at += 1 + rng.below(longest),
                    1 => {
                        for k in 0..1 + rng.below(4) {
                            new.push(format!("new {seed} {at} {k}"));
                        }
                    }
                    2 => {
                        new.push(format!("changed {seed} {at}"));
                        at += 1;
                    }
                    _ => {
                        new.push(kept.clone());
                        at += 1;
                    }
                }
            }
            let end = if seed % 3 == 0 { "" } else { "\n" };
            let (old, new) = (old.join("\n") + "\n", new.join("\n") + end);
            diff(Some(&old), &new, &[])
        })
        .collect()
}

/// `side_rows` as it was before B-D3.
fn old_side_rows<'a>(
    hunks: &[HunkRows],
    side: Side,
    old_rows: u32,
    new_rows: u32,
    collapse: impl Into<Collapse<'a>>,
) -> Vec<Row> {
    let (rows, status) = match side {
        Side::Old => (old_rows, Status::Deleted),
        Side::New => (new_rows, Status::Added),
    };
    let changes: Vec<Range<u32>> = hunks
        .iter()
        .map(|hunk| match side {
            Side::Old => hunk.old.clone(),
            Side::New => hunk.new.clone(),
        })
        .collect();
    let mut empty: Vec<(u32, u32)> = spacers(hunks)
        .into_iter()
        .chain(end_spacer(hunks, old_rows, new_rows))
        .filter(|spacer| spacer.side == side)
        .map(|spacer| (spacer.before_row, spacer.rows))
        .collect();
    let mut cursor = ChangeCursor {
        changes: &changes,
        next: 0,
    };
    let mut out = Vec::new();
    walk(&parts(&changes, rows, collapse), &mut out, |row, out| {
        let here: u32 = empty
            .iter_mut()
            .filter(|(before, _)| *before == row)
            .map(|(_, rows)| std::mem::take(rows))
            .sum();
        if here > 0 {
            out.push(Row::Spacer { rows: here });
        }
        let status = if cursor.holds(row) {
            status
        } else {
            Status::Unchanged
        };
        out.push(Row::Line { row, status });
    });
    let rest: u32 = empty.iter().map(|(_, rows)| rows).sum();
    if rest > 0 {
        out.push(Row::Spacer { rows: rest });
    }
    out
}

#[test]
fn the_generated_diffs_have_spacers_and_deletion_only_hunks() {
    let diffs = generated_diffs();
    let hunks: Vec<HunkRows> = diffs.iter().flat_map(FileDiff::hunk_rows).collect();
    assert!(hunks.len() > 30 * 20, "{}", hunks.len());
    let long_deletion = hunks.iter().any(|h| h.new.is_empty() && h.old.len() > 10);
    assert!(long_deletion);
    assert!(hunks.iter().any(|hunk| hunk.old.is_empty()));
    assert!(hunks.iter().any(|hunk| hunk.old.len() != hunk.new.len()));
}

#[test]
fn side_rows_equal_the_old_walk_on_generated_diffs() {
    for (n, diff) in generated_diffs().iter().enumerate() {
        let hunks = diff.hunk_rows();
        let opened: Vec<usize> = (0..hunks.len()).step_by(3).collect();
        let collapses = [
            Collapse::from(false),
            Collapse::from(true),
            Collapse {
                on: true,
                opened: &opened,
            },
        ];
        for collapse in collapses {
            for side in [Side::Old, Side::New] {
                let (old_rows, new_rows) = (diff.old_rows(), diff.new_rows());
                assert_eq!(
                    side_rows(&hunks, side, old_rows, new_rows, collapse),
                    old_side_rows(&hunks, side, old_rows, new_rows, collapse),
                    "diff {n}, {side:?}, collapsed {}",
                    collapse.on
                );
            }
        }
    }
}
