//! Go to Definition on the working tree's side of the diff (T-0434). The side shows rows of the
//! diff, not the file: an inline diff mixes in deleted lines. So a place of the shown text is
//! mapped to the same place of the working tree's file, and the lookup runs on that file and its
//! parse. A deleted line, and the last commit's side, have no jump.

use std::ops::Range;

use gpui::App;
use natamux_syntax::definitions::definitions;
use natamux_syntax::lookup::Lookup;

use super::{DiffDecor, DiffSide};
use crate::text_view::code_jump::{Jump, bare_jump, row_column, tree_jump, word_at};
use crate::text_view::highlight::Syntax;
use crate::text_view::text_input::TextInput;

/// The byte of the file that byte `at` of the shown text is, when the line is a line of that
/// file (`own`). `line_start` is where the shown line starts, `row` its row in the file and
/// `lines` the file's line ranges. The column is kept, clamped to the line.
pub(super) fn file_byte(
    own: bool,
    line_start: usize,
    row: u32,
    at: usize,
    lines: &[Range<usize>],
) -> Option<usize> {
    if !own {
        return None;
    }
    let line = lines.get(row as usize)?;
    let column = at.checked_sub(line_start)?;
    Some(line.start + column.min(line.len()))
}

impl DiffDecor {
    /// The byte of the working tree's file for byte `at` of the shown text. None: the side is
    /// the last commit's, or the line is a deleted one.
    pub(super) fn source_byte(&self, at: usize) -> Option<usize> {
        let source = self.own_source().filter(|_| self.new_side)?;
        let index = self.rows.line_at(at);
        let line = self.rows.lines.get(index)?;
        file_byte(
            self.own_line(index),
            *self.rows.line_starts.get(index)?,
            line.row,
            at,
            &source.lines,
        )
    }
}

impl TextInput {
    /// Whether Go to Definition may start at shown byte `at`: always for a view that is no diff
    /// side; for a side only on a line of the working tree's file.
    pub(in crate::text_view) fn jump_line(&self, at: usize) -> bool {
        match self.code.as_ref().and_then(|code| code.diff.as_ref()) {
            None => true,
            Some(decor) => decor.source_byte(at).is_some(),
        }
    }
}

impl DiffSide {
    /// Turns Go to Definition on: Mod+click and Mod+hover. The side's owner hears the event.
    pub fn set_jumps(&self, cx: &mut App) {
        self.input.update(cx, |input, _| {
            if let Some(code) = input.code.as_mut() {
                code.jump = true;
            }
        });
    }

    /// The lookup of the name at shown byte `at`, or at the caret. None: no word, a deleted line,
    /// or not the working tree's side. Without a parsed tree it is the bare name.
    pub fn jump_at(&self, at: Option<usize>, cx: &App) -> Option<Jump> {
        let input = self.input.read(cx);
        let code = input.code.as_ref()?;
        let decor = code.diff.as_ref()?;
        let shown = at.unwrap_or_else(|| input.model.head());
        let at = decor.source_byte(shown)?;
        let source = decor.own_source()?;
        let text = source.text.clone();
        let word = word_at(&text, at, input.word_chars())?;
        let lang = code.lang?;
        // The anchor is of the shown text, which has the deleted lines of an inline diff.
        let anchor = word_at(input.model.text(), shown, input.word_chars())
            .and_then(|range| input.name_anchor(range));
        let Some(tree) = source.syntax.as_ref().and_then(Syntax::tree) else {
            return Some(bare_jump(text, word, anchor));
        };
        let buffer = text.clone();
        let defs_of = |_: &Lookup| definitions(lang, tree, &buffer);
        Some(tree_jump((lang, tree), text, at, word, anchor, defs_of))
    }

    /// Shows `text` as the Mod+hover hint over the current link (shown byte `at`); None hides it.
    pub fn set_hint(&self, at: usize, text: Option<String>, cx: &mut App) {
        self.input
            .update(cx, |input, cx| input.set_hint(at, text, cx));
    }

    /// The caret as a 0-based row and column of the working tree's file; the top when the caret
    /// is on a deleted line.
    pub fn caret_place(&self, cx: &App) -> (u32, u32) {
        let input = self.input.read(cx);
        let decor = input.code.as_ref().and_then(|code| code.diff.as_ref());
        let place = decor.and_then(|decor| {
            let at = decor.source_byte(input.model.head())?;
            Some(row_column(&decor.own_source()?.text, at))
        });
        place.unwrap_or((0, 0))
    }
}

#[cfg(test)]
#[path = "diff_jump_tests.rs"]
mod tests;
