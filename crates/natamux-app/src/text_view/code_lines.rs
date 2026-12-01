//! The lines of a code view's text, kept once per text version: where each line starts and what
//! the indent guides need to know of it. One edit moves the index in place, so a key does not
//! scan the whole file for a row, a point of the syntax tree or the guides.

use std::ops::Range;

use tree_sitter::Point;

use super::super::text_input::TAB_SIZE;
use crate::text::model::Splice;

/// One indent guide: the rows it runs over and its depth (0 is the first indent level).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Guide {
    pub start: usize,
    pub end: usize,
    pub depth: usize,
}

pub(in crate::text_view) fn blank(line: &str) -> bool {
    line.trim().is_empty()
}

/// The columns of a line's indent; a tab goes to the next tab stop.
fn columns(line: &str) -> usize {
    let mut column = 0;
    for c in line.chars() {
        match c {
            ' ' => column += 1,
            '\t' => column += TAB_SIZE - column % TAB_SIZE,
            _ => break,
        }
    }
    column
}

/// What the guides need of one line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Fact {
    columns: usize,
    blank: bool,
}

fn fact(line: &str) -> Fact {
    Fact {
        columns: columns(line),
        blank: blank(line),
    }
}

/// The start of each line of a text and the facts of each line.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct LineIndex {
    /// The text version it is of; None before the first build.
    version: Option<u64>,
    starts: Vec<usize>,
    facts: Vec<Fact>,
}

impl LineIndex {
    pub fn new(text: &str, version: u64) -> Self {
        let starts: Vec<usize> = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(at, _)| at + 1))
            .collect();
        let mut index = LineIndex {
            version: Some(version),
            starts,
            facts: Vec::new(),
        };
        index.facts = (0..index.starts.len())
            .map(|row| fact(index.line(text, row)))
            .collect();
        index
    }

    /// Builds it again unless it is of `version` already.
    pub fn ensure(&mut self, text: &str, version: u64) {
        if self.version != Some(version) {
            *self = LineIndex::new(text, version);
        }
    }

    pub fn is_of(&self, version: u64) -> bool {
        self.version == Some(version)
    }

    pub fn rows(&self) -> usize {
        self.starts.len()
    }

    /// The text of line `row`, its end left out.
    fn line<'a>(&self, text: &'a str, row: usize) -> &'a str {
        let start = self.starts.get(row).copied().unwrap_or(text.len());
        let end = self.starts.get(row + 1).map_or(text.len(), |next| next - 1);
        text.get(start..end).unwrap_or_default()
    }

    /// The line of byte `at`.
    pub fn row_of(&self, at: usize) -> usize {
        self.starts
            .partition_point(|start| *start <= at)
            .saturating_sub(1)
    }

    pub fn point(&self, at: usize) -> Point {
        let row = self.row_of(at);
        Point::new(row, at - self.starts.get(row).copied().unwrap_or(0))
    }

    /// The byte range of `lines` (line indices, the end left out).
    pub fn line_bytes(&self, text: &str, lines: &Range<usize>) -> Range<usize> {
        let at = |row: usize| self.starts.get(row).copied().unwrap_or(text.len());
        let start = at(lines.start);
        let end = if lines.end > lines.start {
            at(lines.end)
        } else {
            start
        };
        start..end.max(start)
    }

    /// Moves the index of the text before one replace to `text`, the text after it, of
    /// `version`. False, and the index must be built again, when the replace does not fit.
    pub fn apply(&mut self, splice: &Splice, text: &str, version: u64) -> bool {
        let (start, cut) = (splice.start, splice.start + splice.removed);
        let end = start + splice.inserted;
        let fits = self.version.is_some() && !self.starts.is_empty() && end <= text.len();
        let Some(inserted) = text.get(start..end).filter(|_| fits) else {
            return false;
        };
        let lo = self.starts.partition_point(|s| *s <= start);
        let hi = self.starts.partition_point(|s| *s <= cut);
        let delta = splice.inserted as isize - splice.removed as isize;
        for s in &mut self.starts[hi..] {
            *s = (*s as isize + delta) as usize;
        }
        let fresh: Vec<usize> = inserted
            .match_indices('\n')
            .map(|(at, _)| start + at + 1)
            .collect();
        let rows = fresh.len() + 1;
        self.starts.splice(lo..hi, fresh);
        // Line `lo - 1` holds the start; the old lines up to `hi - 1` are cut into `rows` lines.
        let first = lo - 1;
        let facts: Vec<Fact> = (first..first + rows)
            .map(|row| fact(self.line(text, row)))
            .collect();
        self.facts.splice(first..hi, facts);
        self.version = Some(version);
        // A replace that did not belong to this text leaves a start past its end.
        let sound = self.starts.last().is_some_and(|last| *last <= text.len());
        if !sound {
            self.version = None;
        }
        sound
    }

    /// The indent guides, inner ones first (see `code_rules::guides`).
    pub fn guides(&self) -> Vec<Guide> {
        let mut levels = vec![0; self.facts.len()];
        let mut next = 0;
        for (row, fact) in self.facts.iter().enumerate().rev() {
            if !fact.blank {
                next = fact.columns / TAB_SIZE;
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

    /// The guides drawn as active with the caret on `row` (see `code_rules::active_guides`).
    pub fn active_guides(&self, guides: &[Guide], row: usize) -> Vec<usize> {
        let facts = &self.facts;
        let none = Vec::new();
        if row >= facts.len() {
            return none;
        }
        let is_blank = |at: usize| facts[at].blank;
        let cols = |at: usize| facts[at].columns;
        let previous = |at: usize| (0..at).rev().find(|&row| !is_blank(row));
        let next = |at: usize| (at + 1..facts.len()).find(|&row| !is_blank(row));
        let opens = !is_blank(row)
            && row + 1 < facts.len()
            && !is_blank(row + 1)
            && cols(row + 1) > cols(row);
        let (target, from) = if opens {
            if row == 0 {
                return none;
            }
            (cols(row + 1), row + 1)
        } else if is_blank(row) {
            match (previous(row), next(row)) {
                (Some(above), Some(below)) => (cols(above).max(cols(below)), row),
                _ => (0, row),
            }
        } else {
            (cols(row), row)
        };
        if target == 0 {
            return none;
        }
        let inside = |at: usize| is_blank(at) || cols(at) >= target;
        let mut start = from;
        while start > 0 && inside(start - 1) {
            start -= 1;
        }
        let mut end = from;
        while end + 1 < facts.len() && inside(end + 1) {
            end += 1;
        }
        while end > start && is_blank(end) {
            end -= 1;
        }
        let Some(opener) = previous(start).filter(|_| start > 0) else {
            return none;
        };
        let indent = cols(opener);
        guides
            .iter()
            .enumerate()
            .filter(|(_, guide)| {
                guide.depth * TAB_SIZE == indent && guide.start >= start && guide.end <= end
            })
            .map(|(index, _)| index)
            .collect()
    }
}

#[cfg(test)]
#[path = "code_lines_tests.rs"]
mod tests;
