//! The changed words of a hunk (plan 6.5, split from `diff_model.rs` in T-0402): both texts are
//! cut into tokens (a word, a run of whitespace, a run of one punctuation char) and the tokens
//! are diffed. T-DIFF-1 holds what the old view gave.

use std::ops::Range;

use imara_diff::{Algorithm, Diff, InternedInput};

/// What a char counts as when text is cut into tokens. Each punctuation char is its own class,
/// so only a repeat of the same char stays in one token.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Word,
    Space,
    Punct(char),
}

/// Runs of chars of one class: `==` is one token and `=>` two.
pub(super) fn tokens<'a>(text: &'a str, word_chars: &[char]) -> Vec<&'a str> {
    let class_of = |c: char| {
        if c.is_alphanumeric() || c == '_' || word_chars.contains(&c) {
            Class::Word
        } else if c.is_whitespace() {
            Class::Space
        } else {
            Class::Punct(c)
        }
    };
    let mut cuts: Vec<usize> = text
        .char_indices()
        .zip(text.chars().skip(1))
        .filter(|((_, a), b)| class_of(*a) != class_of(*b))
        .map(|((at, a), _)| at + a.len_utf8())
        .collect();
    cuts.insert(0, 0);
    cuts.push(text.len());
    cuts.windows(2)
        .filter(|w| w[0] < w[1])
        .map(|w| &text[w[0]..w[1]])
        .collect()
}

/// The bytes where each token starts, plus the end.
fn token_starts(tokens: &[&str]) -> Vec<usize> {
    let mut at = 0;
    let mut starts = vec![0];
    for token in tokens {
        at += token.len();
        starts.push(at);
    }
    starts
}

/// A range joins the last one when they touch.
fn push_merged(ranges: &mut Vec<Range<usize>>, range: Range<usize>) {
    if range.is_empty() {
        return;
    }
    match ranges.last_mut() {
        Some(last) if last.end >= range.start => last.end = range.end,
        _ => ranges.push(range),
    }
}

/// The changed words of two texts, as byte ranges of each.
#[cfg(test)]
pub fn word_diff(
    old: &str,
    new: &str,
    word_chars: &[char],
) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    let found = changed_words(old, new, word_chars);
    (found.old, found.new)
}

/// The changed words of two texts, as byte ranges of each, and how many of their tokens changed.
pub(super) struct WordDiff {
    pub(super) old: Vec<Range<usize>>,
    pub(super) new: Vec<Range<usize>>,
    changed: usize,
    tokens: usize,
}

impl WordDiff {
    /// More than half of the tokens changed.
    pub(super) fn rewritten(&self) -> bool {
        self.changed * 2 > self.tokens
    }
}

pub(super) fn changed_words(old: &str, new: &str, word_chars: &[char]) -> WordDiff {
    let old_tokens = tokens(old, word_chars);
    let new_tokens = tokens(new, word_chars);
    let mut input: InternedInput<&str> = InternedInput::default();
    input.update_before(old_tokens.iter().copied());
    input.update_after(new_tokens.iter().copied());
    let old_at = token_starts(&old_tokens);
    let new_at = token_starts(&new_tokens);
    let mut found = WordDiff {
        old: Vec::new(),
        new: Vec::new(),
        changed: 0,
        tokens: old_tokens.len() + new_tokens.len(),
    };
    for hunk in Diff::compute(Algorithm::Histogram, &input).hunks() {
        let range =
            |at: &[usize], tokens: Range<u32>| at[tokens.start as usize]..at[tokens.end as usize];
        found.changed += hunk.before.len() + hunk.after.len();
        push_merged(&mut found.old, range(&old_at, hunk.before));
        push_merged(&mut found.new, range(&new_at, hunk.after));
    }
    found
}
