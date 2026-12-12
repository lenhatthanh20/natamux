//! How the syntax tree of a code view follows the text, and the line index it kept for that.
//! The model's replaces of one key give the tree edit with no copy of the text and no scan of
//! it; when they do not line up, one edit is guessed from the two texts as before.

use gpui::Context;
use tree_sitter::{InputEdit, Point};

use super::Code;
use crate::files::file_types::{self, lang_of};
use crate::git::languages::Lang;
use crate::text::model::{Logged, Splice};
use crate::text_view::code_rules::LineIndex;
use crate::text_view::code_runs::input_edit;
use crate::text_view::highlight::Syntax;
use crate::text_view::text_input::TextInput;

/// An edit that changes nothing: for a tree that is not there yet.
pub(super) fn no_edit() -> InputEdit {
    InputEdit {
        start_byte: 0,
        old_end_byte: 0,
        new_end_byte: 0,
        start_position: Point::new(0, 0),
        old_end_position: Point::new(0, 0),
        new_end_position: Point::new(0, 0),
    }
}

/// How the tree's text became the text.
enum Moved {
    Same,
    Edit(InputEdit),
    Unknown,
}

/// The edit from the one replace in `log`, with the index moved along. Unknown when the list
/// does not hold exactly one replace that fits the lengths.
fn one_edit(
    log: &Logged,
    lines: &mut LineIndex,
    text: &str,
    version: u64,
    old_len: usize,
) -> Moved {
    let [(splice, removed)] = log.edits.as_slice() else {
        return Moved::Unknown;
    };
    let Splice {
        start,
        removed: cut,
        inserted,
    } = *splice;
    let fits = cut == removed.len()
        && start + cut <= old_len
        && (old_len + inserted).checked_sub(cut) == Some(text.len())
        && start + inserted <= text.len();
    // A whole new text (`set_text`) goes to the byte diff, which finds the small change in it.
    let whole = start == 0 && cut == old_len && old_len > 0;
    if !fits || whole {
        return Moved::Unknown;
    }
    if !(lines.is_of(log.from) && lines.apply(splice, text, version)) {
        *lines = LineIndex::new(text, version);
    }
    let before = lines.point(start);
    // The part before `start` is the same in both texts, so its point is too.
    let old_end = match removed.rfind('\n') {
        None => Point::new(before.row, before.column + cut),
        Some(at) => Point::new(
            before.row + removed.bytes().filter(|b| *b == b'\n').count(),
            cut - at - 1,
        ),
    };
    Moved::Edit(InputEdit {
        start_byte: start,
        old_end_byte: start + cut,
        new_end_byte: start + inserted,
        start_position: before,
        old_end_position: old_end,
        new_end_position: lines.point(start + inserted),
    })
}

/// The text before the replaces of `log`, from the text after them; None when they do not fit.
fn text_before(log: &Logged, text: &str, old_len: usize) -> Option<String> {
    let mut old = text.to_owned();
    for (splice, removed) in log.edits.iter().rev() {
        let end = splice.start.checked_add(splice.inserted)?;
        if end > old.len() || !old.is_char_boundary(splice.start) || !old.is_char_boundary(end) {
            return None;
        }
        old.replace_range(splice.start..end, removed);
    }
    (old.len() == old_len).then_some(old)
}

/// The edit that moves the tree of `code` to `text` (of model `version`), and notes that it is
/// there. None when the text is the one the tree has. `logged` is what the model took since the
/// last call; it counts only when it started at the version of the tree.
pub(super) fn tree_edit(
    code: &mut Code,
    text: &str,
    version: u64,
    logged: Option<&Logged>,
) -> Option<InputEdit> {
    let mut kept = code.caches.borrow_mut();
    let lines = &mut kept.lines;
    let (known, old_len) = (code.parsed, code.parsed_len);
    let log = logged.filter(|log| known == Some(log.from));
    let mut moved = if known == Some(version) && text.len() == old_len {
        Moved::Same
    } else {
        log.map_or(Moved::Unknown, |log| {
            one_edit(log, lines, text, version, old_len)
        })
    };
    if matches!(moved, Moved::Unknown)
        && let Some(log) = log
        && let Some(old) = text_before(log, text, old_len)
    {
        moved = if old == text {
            Moved::Same
        } else {
            Moved::Edit(input_edit(&old, text))
        };
    }
    lines.ensure(text, version);
    let end = lines.point(text.len());
    let edit = match moved {
        Moved::Same => None,
        Moved::Edit(edit) => Some(edit),
        Moved::Unknown => Some(InputEdit {
            start_byte: 0,
            old_end_byte: old_len,
            new_end_byte: text.len(),
            start_position: Point::new(0, 0),
            old_end_position: code.parsed_end,
            new_end_position: end,
        }),
    };
    code.parsed = Some(version);
    code.parsed_len = text.len();
    code.parsed_end = end;
    edit
}

impl Code {
    /// Takes `lang` and drops the tree and the colours of the old one. False: it is the same.
    fn retype(&mut self, lang: Option<&'static Lang>) -> bool {
        let same = match (self.lang, lang) {
            (Some(old), Some(new)) => std::ptr::eq(old, new),
            (None, None) => true,
            _ => false,
        };
        if same {
            return false;
        }
        self.lang = lang;
        self.syntax = lang.and_then(|lang| Syntax::new(lang).ok());
        self.parsed = None;
        self.parsed_len = 0;
        self.parsed_end = Point::new(0, 0);
        self._parse = None;
        self.link = None;
        self.colors += 1;
        true
    }
}

impl TextInput {
    /// An open file kept the language it was opened with: a `.phpx` file opened before its
    /// extension was given to PHP stayed plain text, also after closing and opening its tab.
    /// From now on the file takes the language its path has when the file types change.
    pub(super) fn follow_file_types_from_now(&mut self, cx: &mut Context<Self>) {
        let watch = file_types::observe(cx, |input, cx| {
            let path = input.code.as_ref().and_then(|code| code.path.clone());
            let Some(path) = path else {
                return;
            };
            let lang = lang_of(&path, cx);
            if input.code.as_mut().is_some_and(|code| code.retype(lang)) {
                input.sync_code(cx);
                cx.notify();
            }
        });
        self.keep(watch);
    }

    /// Runs `f` with the line index of the text and the text, built when the text has a new
    /// version. `f` must not ask for the index again.
    pub(in crate::text_view) fn with_lines<R>(&self, f: impl FnOnce(&LineIndex, &str) -> R) -> R {
        let text = self.model.text();
        let Some(code) = self.code.as_ref() else {
            return f(&LineIndex::new(text, 0), text);
        };
        let mut kept = code.caches.borrow_mut();
        kept.lines.ensure(text, self.model.version());
        f(&kept.lines, text)
    }
}

#[cfg(test)]
#[path = "code_tree_tests.rs"]
mod tests;
