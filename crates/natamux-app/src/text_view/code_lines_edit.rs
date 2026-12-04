//! Line commands of the full boxes past the ones in `text_input.rs` (T-0402):
//! - Ctrl+Shift+J joins the caret's line with the next one, or the lines of the selection;
//! - Alt+Shift+Up copies the lines of the selection, and the selection stays on the upper copy.

use std::ops::Range;

use gpui::{Context, Window};

use super::text_input::TextInput;
use crate::text::minimal::Edit;
use crate::text::motion;

/// The edits that join the lines of `block` (a whole-lines range of `text`), and where the last
/// join is in the text after them. One line: it joins with the line below. A line break and the
/// indent after it become one space; no space when the line before ends with whitespace or is
/// empty, or the line after has no text.
fn join_edits(text: &str, block: Range<usize>) -> Option<(Vec<Edit>, usize)> {
    let end = if text[block.clone()].contains('\n') {
        block.end
    } else if block.end < text.len() {
        motion::line_end(text, block.end + 1)
    } else {
        return None;
    };
    let mut edits = Vec::new();
    let mut shift: isize = 0;
    let mut caret = block.start;
    for (at, _) in text[block.start..end].match_indices('\n') {
        let at = block.start + at;
        let rest = &text[at + 1..];
        let indent = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        let after = at + 1 + indent;
        let next_empty = after >= text.len() || text[after..].starts_with('\n');
        let before_blank = at == motion::line_start(text, at) || text[..at].ends_with([' ', '\t']);
        let glue = if next_empty || before_blank { "" } else { " " };
        caret = (at as isize + shift) as usize;
        shift += glue.len() as isize - (after - at) as isize;
        edits.push(Edit {
            range: at..after,
            text: glue.to_owned(),
        });
    }
    Some((edits, caret))
}

impl TextInput {
    /// Ctrl+Shift+J: one step; the caret goes to the last join.
    pub(super) fn join_lines(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        let block = self.line_block(self.model.selection().range());
        let Some((edits, caret)) = join_edits(self.model.text(), block) else {
            return;
        };
        self.edit_all(&edits, caret, caret, cx);
    }

    /// Alt+Shift+Up: the copy goes in below, so the selection is on the upper one as it is.
    pub(super) fn duplicate_lines_up(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        let selection = self.model.selection();
        let block = self.line_block(selection.range());
        let edit = Edit {
            range: block.end..block.end,
            text: format!("\n{}", &self.model.text()[block.clone()]),
        };
        self.edit_all(&[edit], selection.anchor, selection.head, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn joined(text: &str, block: Range<usize>) -> Option<(String, usize)> {
        let (edits, caret) = join_edits(text, block)?;
        let mut out = text.to_owned();
        for edit in edits.iter().rev() {
            out.replace_range(edit.range.clone(), &edit.text);
        }
        Some((out, caret))
    }

    #[test]
    fn a_line_joins_the_next_with_one_space_for_the_break_and_the_indent() {
        assert_eq!(
            joined("foo(\n    bar)", 0..4),
            Some(("foo( bar)".to_owned(), 4))
        );
    }

    #[test]
    fn no_space_after_whitespace_or_before_an_empty_line() {
        assert_eq!(joined("a \n  b", 0..2), Some(("a b".to_owned(), 2)));
        assert_eq!(joined("a\n\nb", 0..1), Some(("a\nb".to_owned(), 1)));
        assert_eq!(joined("\n  b", 0..0), Some(("b".to_owned(), 0)));
    }

    #[test]
    fn the_lines_of_a_selection_become_one_line() {
        let text = "a\n  b\n\tc\nd";
        assert_eq!(joined(text, 0..8), Some(("a b c\nd".to_owned(), 3)));
    }

    #[test]
    fn the_last_line_joins_nothing() {
        assert_eq!(joined("a\nb", 2..3), None);
    }

    #[test]
    fn text_of_more_than_one_byte_per_char_keeps_its_offsets() {
        assert_eq!(joined("é\n  日本", 0..2), Some(("é 日本".to_owned(), 2)));
    }
}
