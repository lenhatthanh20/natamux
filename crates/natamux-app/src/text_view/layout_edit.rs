//! A layout made from the last one after an edit. The lines before and after the part the edit
//! changed (in the text or in its runs) are taken as they are, moved by what the edit added; only
//! the part between is split and laid out. A key in a long file then does not compare every line
//! with the old one (`editor_type_50000_draw`), which reads each line's rows from memory.

use gpui::{SharedString, TextRun, Window};

use super::{Layout, LayoutKey, Line, RunCursor, line_from};

/// Bytes compared at once: a slice compare is much faster than a byte loop.
const CHUNK: usize = 256;

/// What an edit changed in a layout: old lines `head..tail` became `fresh`; the lines after moved
/// by `delta` bytes and `row_shift` rows.
pub(super) struct Edit {
    head: usize,
    tail: usize,
    fresh: Vec<Line>,
    delta: isize,
    row_shift: isize,
}

/// The bytes `a` and `b` share at their start.
fn prefix_len(a: &[u8], b: &[u8]) -> usize {
    let most = a.len().min(b.len());
    let mut at = 0;
    while at + CHUNK <= most && a[at..at + CHUNK] == b[at..at + CHUNK] {
        at += CHUNK;
    }
    while at < most && a[at] == b[at] {
        at += 1;
    }
    at
}

/// The bytes `a` and `b` share at their end, at most `room`, which is no more than either length.
fn suffix_len(a: &[u8], b: &[u8], room: usize) -> usize {
    let (a, b) = (&a[a.len() - room..], &b[b.len() - room..]);
    let mut end = room;
    while end >= CHUNK && a[end - CHUNK..end] == b[end - CHUNK..end] {
        end -= CHUNK;
    }
    while end > 0 && a[end - 1] == b[end - 1] {
        end -= 1;
    }
    room - end
}

/// The two runs differ at most in their length.
fn same_style(a: &TextRun, b: &TextRun) -> bool {
    a.font == b.font
        && a.color == b.color
        && a.background_color == b.background_color
        && a.underline == b.underline
        && a.strikethrough == b.strikethrough
}

/// The bytes the runs `a` and `b` style the same way, walked from their first runs together:
/// whole runs that are the same, then the shorter part of the first two of one style.
fn runs_shared<'a>(
    a: impl Iterator<Item = &'a TextRun>,
    b: impl Iterator<Item = &'a TextRun>,
) -> usize {
    let mut shared = 0;
    for (a, b) in a.zip(b) {
        if a == b {
            shared += a.len;
            continue;
        }
        if same_style(a, b) {
            shared += a.len.min(b.len);
        }
        break;
    }
    shared
}

/// `runs_shared` from the end of the runs `a` (of `a_len` bytes) and `b` (of `b_len`). Zero
/// when the runs do not cover their text: then their ends do not line up.
fn runs_shared_end(a: &[TextRun], a_len: usize, b: &[TextRun], b_len: usize) -> usize {
    let total = |runs: &[TextRun]| runs.iter().map(|run| run.len).sum::<usize>();
    if total(a) != a_len || total(b) != b_len {
        return 0;
    }
    runs_shared(a.iter().rev(), b.iter().rev())
}

/// The rows of `lines`, without the spacers below the last line.
fn rows_of(lines: &[Line]) -> usize {
    lines
        .last()
        .map_or(0, |line| line.first_row + line.row_starts.len())
}

impl Line {
    /// The same line `delta` bytes and `row_shift` rows on.
    fn moved(&self, delta: isize, row_shift: isize) -> Line {
        Line {
            start: self.start.wrapping_add_signed(delta),
            len: self.len,
            first_row: self.first_row.wrapping_add_signed(row_shift),
            row_starts: self.row_starts.clone(),
            rows: self.rows.clone(),
            tabs: self.tabs.clone(),
            most: self.most,
        }
    }
}

impl Layout {
    /// The lines of this layout fit a layout at `key`: the same wrap and look, the same spacers,
    /// and no placeholder, whose rows do not follow the lines.
    pub(super) fn takes_edit(&self, key: &LayoutKey) -> bool {
        let old = &self.key;
        (old.width, &old.font, old.font_size, old.color, &old.blocks)
            == (key.width, &key.font, key.font_size, key.color, &key.blocks)
            && old.placeholder.is_none()
            && key.placeholder.is_none()
    }

    /// The lines that change when this layout's text and runs become `text` and `runs`: the
    /// lines in the start and in the end that both texts and both runs share are kept, the lines
    /// between are made (an old line with the same text and runs still gives its rows). None
    /// when the changed part does not fall on line edges, which should not happen, and when a
    /// layout with spacers would gain or lose lines: its spacers are per line.
    pub(super) fn edit_of(
        &self,
        key: &LayoutKey,
        text: &SharedString,
        runs: &[TextRun],
        window: &Window,
    ) -> Option<Edit> {
        let (old_len, new_len) = (self.text.len(), text.len());
        let same = prefix_len(self.text.as_bytes(), text.as_bytes());
        let before = same.min(runs_shared(self.runs.iter(), runs.iter()));
        // Room from `before`, not `same`: when only the runs changed (a diff side's coloured
        // window moved) the text is all prefix, and the lines below the runs' change are kept.
        let room = old_len.min(new_len) - before;
        let same_end = suffix_len(self.text.as_bytes(), text.as_bytes(), room);
        let runs_end = runs_shared_end(&self.runs, old_len, runs, new_len);
        let after = same_end.min(runs_end);
        // A kept first line ends, its line break too, inside `before`; a kept last line starts,
        // the line break before it too, inside `after`. As `before + after` is at most the
        // shorter length, the two never meet.
        let head = self
            .lines
            .partition_point(|line| line.start + line.len < before);
        let tail = self
            .lines
            .partition_point(|line| line.start == 0 || line.start + after <= old_len)
            .max(head);
        let delta = new_len as isize - old_len as isize;
        let from = self.lines.get(head).map_or(0, |line| line.start);
        let to = match self.lines.get(tail) {
            Some(line) => line.start.saturating_sub(1).wrapping_add_signed(delta),
            None => new_len,
        };
        let middle = text.get(from..to)?;
        let made = middle.split('\n').count();
        let blocks = key.blocks.as_deref();
        if blocks.is_some() && made != tail - head {
            return None;
        }
        let above = |index: usize| blocks.and_then(|b| b.get(index).copied()).unwrap_or(0);
        // New line `index` was old line `index + shift` below the edit.
        let shift = tail as isize - head as isize - made as isize;
        let mut row = self.lines.get(head).map_or(0, |line| line.first_row);
        let (mut cursor, mut line_runs) = (RunCursor::new(runs), Vec::new());
        let mut start = from;
        let mut fresh = Vec::with_capacity(made);
        for (at, source) in middle.split('\n').enumerate() {
            // The first line's row already has the spacers above it.
            if at > 0 {
                row += above(head + at);
            }
            cursor.take_into(start..start + source.len(), &mut line_runs);
            let (index, old) = (head + at, (self.lines.as_slice(), shift));
            let line = line_from(index, source, (start, row), &line_runs, old, key, window);
            row += line.row_starts.len();
            start += source.len() + 1;
            fresh.push(line);
        }
        let old_row = match self.lines.get(tail) {
            Some(line) => {
                row += above(tail);
                line.first_row
            }
            None => rows_of(&self.lines),
        };
        Some(Edit {
            head,
            tail,
            fresh,
            delta,
            row_shift: row as isize - old_row as isize,
        })
    }

    /// The layout of `text` with `runs` at `key`: this one with `edit` made.
    pub(super) fn with_edit(
        &self,
        edit: Edit,
        key: LayoutKey,
        text: &SharedString,
        runs: &[TextRun],
        window: &Window,
    ) -> Layout {
        let Edit {
            head,
            tail,
            fresh,
            delta,
            row_shift,
        } = edit;
        let after = &self.lines[tail..];
        let mut lines = Vec::with_capacity(head + fresh.len() + after.len());
        lines.extend(self.lines[..head].iter().map(|line| line.moved(0, 0)));
        lines.extend(fresh);
        lines.extend(after.iter().map(|line| line.moved(delta, row_shift)));
        let below = key.blocks.as_deref().and_then(|b| b.get(lines.len()));
        let rows = rows_of(&lines) + below.copied().unwrap_or(0);
        Layout::assemble(key, lines, rows, (text.clone(), runs.to_vec()), window)
    }
}

#[cfg(test)]
#[path = "layout_edit_tests.rs"]
mod tests;
