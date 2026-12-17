//! What the occurrence marks of a code view search for (T-0445): the selected text, or with
//! nothing selected the word at the caret, as PhpStorm marks the identifier under the caret.
//! Plain Rust, no gpui.

use std::ops::Range;

use super::code_rules::find_all;
use crate::text::motion::{is_word_char, word_around_in};

/// The shortest word the caret marks: one letter is in too many places to help.
const MIN_WORD_CHARS: usize = 2;

/// More places than this show no marks: they are too many to help, and each one costs a frame.
pub(super) const MAX_MARKS: usize = 2_000;

/// What to search for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Query {
    pub text: String,
    /// From the caret, not from a selection: only whole words in the same case match, and the
    /// word at the caret is marked too.
    pub word: bool,
}

/// The query of a selection: the selected text when it is on one line and not blank, else the
/// word the caret is in or directly after. `extra` are the language's own word chars.
pub(super) fn query_at(text: &str, selection: Range<usize>, extra: &str) -> Option<Query> {
    if !selection.is_empty() {
        let selected = &text[selection];
        return (!selected.trim().is_empty() && !selected.contains('\n')).then(|| Query {
            text: selected.to_owned(),
            word: false,
        });
    }
    let word = caret_word(text, selection.start, extra)?;
    (word.chars().count() >= MIN_WORD_CHARS).then(|| Query {
        text: word.to_owned(),
        word: true,
    })
}

/// The word around `caret` by the rule of "Select the word at the cursor". That rule takes the
/// run after the caret first, so at the end of a word (`foo|(`) the word before is tried next.
fn caret_word<'a>(text: &'a str, caret: usize, extra: &str) -> Option<&'a str> {
    let is_word = |range: &(usize, usize)| {
        text[range.0..range.1]
            .chars()
            .next()
            .is_some_and(|c| is_word_char(c, extra))
    };
    let before = text[..caret].chars().next_back();
    let around = word_around_in(text, caret, extra);
    let found = if is_word(&around) {
        around
    } else {
        let before = before.filter(|c| is_word_char(*c, extra))?;
        word_around_in(text, caret - before.len_utf8(), extra)
    };
    is_word(&found).then(|| &text[found.0..found.1])
}

/// The places of `query` in `text`.
pub(super) fn find_query(text: &str, query: &Query, extra: &str) -> Vec<Range<usize>> {
    let mut found = find_all(text, &query.text);
    if query.word {
        found.retain(|range| {
            let before = text[..range.start].chars().next_back();
            let after = text[range.end..].chars().next();
            text[range.clone()] == query.text
                && !before.is_some_and(|c| is_word_char(c, extra))
                && !after.is_some_and(|c| is_word_char(c, extra))
        });
    }
    found
}

/// `find_query`, or nothing when the places pass `MAX_MARKS`.
pub(super) fn find_marks(text: &str, query: &Query, extra: &str) -> Vec<Range<usize>> {
    let found = find_query(text, query, extra);
    if found.len() > MAX_MARKS {
        return Vec::new();
    }
    found
}

#[cfg(test)]
#[path = "code_occurrences_tests.rs"]
mod tests;
