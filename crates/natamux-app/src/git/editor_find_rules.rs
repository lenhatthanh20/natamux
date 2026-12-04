//! The match rules of the find bar of the diff and the editor tab (T-0316): byte ranges of a term
//! in a text, plain or as a regular expression, with or without Match case and Whole word; and
//! the edits of Replace and Replace all (T-0402).

use std::ops::Range;

use regex::{Regex, RegexBuilder};

use crate::terminals::find_rules::{FindResults, find_count_label};
use crate::text::minimal::Edit;

/// More matches than this are not drawn or counted.
pub const MAX_MATCHES: usize = 10_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadRegex;

/// The switches of the find bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FindOptions {
    pub match_case: bool,
    pub whole_word: bool,
    pub regex: bool,
}

fn matcher(term: &str, options: FindOptions) -> Result<Regex, BadRegex> {
    let pattern = if options.regex {
        term.to_owned()
    } else {
        regex::escape(term)
    };
    RegexBuilder::new(&pattern)
        .case_insensitive(!options.match_case)
        .multi_line(true)
        .build()
        .map_err(|_| BadRegex)
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Whether `range` of `text` starts and ends at a word edge: no word char touches a word char
/// across its start or its end.
fn at_word_edges(text: &str, range: &Range<usize>) -> bool {
    let inside = &text[range.clone()];
    let joined =
        |a: Option<char>, b: Option<char>| a.is_some_and(is_word) && b.is_some_and(is_word);
    !joined(
        text[..range.start].chars().next_back(),
        inside.chars().next(),
    ) && !joined(inside.chars().next_back(), text[range.end..].chars().next())
}

/// Whether the bar counts the match at `range`: a match of no width (such as `^`) has nothing
/// to draw, and Whole word wants word edges.
fn counts(text: &str, range: &Range<usize>, options: FindOptions) -> bool {
    !range.is_empty() && (!options.whole_word || at_word_edges(text, range))
}

/// The ranges of `term` in `text`, in order. An empty term finds nothing.
pub fn find_ranges(
    text: &str,
    term: &str,
    options: FindOptions,
) -> Result<Vec<Range<usize>>, BadRegex> {
    if term.is_empty() {
        return Ok(Vec::new());
    }
    Ok(matcher(term, options)?
        .find_iter(text)
        .map(|found| found.range())
        .filter(|range| counts(text, range, options))
        .take(MAX_MATCHES)
        .collect())
}

/// The edits that put `with` in place of the matches of `term` in `text`, front to back: every
/// match, or only the one at `only`. With Regex on, `with` may name groups (`$1`, `$0`); else it
/// goes in as it is.
pub fn replace_edits(
    text: &str,
    term: &str,
    options: FindOptions,
    with: &str,
    only: Option<&Range<usize>>,
) -> Result<Vec<Edit>, BadRegex> {
    if term.is_empty() {
        return Ok(Vec::new());
    }
    let found = matcher(term, options)?;
    let mut edits = Vec::new();
    for groups in found.captures_iter(text) {
        let Some(range) = groups.get(0).map(|whole| whole.range()) else {
            continue;
        };
        if only.is_some_and(|only| range.start > only.start) {
            break;
        }
        if !counts(text, &range, options) || only.is_some_and(|only| *only != range) {
            continue;
        }
        let mut new = String::new();
        if options.regex {
            groups.expand(with, &mut new);
        } else {
            new.push_str(with);
        }
        edits.push(Edit { range, text: new });
    }
    Ok(edits)
}

/// "3 of 12", "No results", "Invalid regex", or "10000+" past the cap.
pub fn count_label(term: &str, results: Option<FindResults>, invalid: bool) -> String {
    if term.is_empty() {
        return String::new();
    }
    if invalid {
        return "Invalid regex".to_owned();
    }
    match results {
        Some((None, MAX_MATCHES)) => format!("{MAX_MATCHES}+"),
        Some((Some(index), MAX_MATCHES)) => format!("{} of {MAX_MATCHES}+", index + 1),
        _ => find_count_label(term, results),
    }
}

/// The first match that starts at or after the caret, or the first one when none does.
pub fn first_after(matches: &[Range<usize>], caret: usize) -> usize {
    matches
        .iter()
        .position(|range| range.start >= caret)
        .unwrap_or(0)
}

/// The match Enter (`forward`) or Shift+Enter goes to: from `active`, or from `first` (the first
/// match after the cursor) when none is active yet. Wraps at both ends.
pub fn step_match(
    active: Option<usize>,
    first: usize,
    count: usize,
    forward: bool,
) -> Option<usize> {
    if count == 0 {
        return None;
    }
    Some(match (active, forward) {
        (None, true) => first.min(count - 1),
        (None, false) => (first + count - 1) % count,
        (Some(at), true) => (at + 1) % count,
        (Some(at), false) => (at + count - 1) % count,
    })
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;

    fn options(match_case: bool, regex: bool) -> FindOptions {
        FindOptions {
            match_case,
            regex,
            whole_word: false,
        }
    }

    fn found(text: &str, term: &str, case: bool, regex: bool) -> Vec<Range<usize>> {
        find_ranges(text, term, options(case, regex)).unwrap_or_default()
    }

    fn words(match_case: bool, regex: bool) -> FindOptions {
        FindOptions {
            whole_word: true,
            ..options(match_case, regex)
        }
    }

    fn replaced(text: &str, edits: &[Edit]) -> String {
        let mut out = text.to_owned();
        for edit in edits.iter().rev() {
            out.replace_range(edit.range.clone(), &edit.text);
        }
        out
    }

    #[test]
    fn whole_word_wants_a_word_edge_at_both_ends() {
        let text = "a cat. concat cat_1 Cat";
        assert_eq!(
            find_ranges(text, "cat", words(false, false)),
            Ok(vec![2..5, 20..23])
        );
        assert_eq!(find_ranges(text, "cat", words(true, false)), Ok(vec![2..5]));
        // With a regex, and with a term that starts with no word char.
        assert_eq!(
            find_ranges("ab abc ab", "a.", words(false, true)),
            Ok(vec![0..2, 7..9])
        );
        assert_eq!(
            find_ranges("f(x) (x)y", "(x)", words(false, false)),
            Ok(vec![1..4, 5..8])
        );
        assert_eq!(
            find_ranges("việt việtnam", "việt", words(false, false)),
            Ok(vec![0..6])
        );
    }

    #[test]
    fn replace_all_changes_every_match() {
        let text = "foo Foo food";
        let edits = replace_edits(text, "foo", options(false, false), "x", None).unwrap();
        assert_eq!(replaced(text, &edits), "x x xd");
        let edits = replace_edits(text, "foo", words(true, false), "x", None).unwrap();
        assert_eq!(replaced(text, &edits), "x Foo food");
    }

    #[test]
    fn replace_changes_only_the_match_asked_for() {
        let text = "a a a";
        let edits = replace_edits(text, "a", options(false, false), "bb", Some(&(2..3))).unwrap();
        assert_eq!(replaced(text, &edits), "a bb a");
        let none = replace_edits(text, "a", options(false, false), "b", Some(&(1..2))).unwrap();
        assert!(none.is_empty());
    }

    #[test]
    fn a_regex_replace_can_name_its_groups_and_a_plain_one_cannot() {
        let text = "me@host";
        let pattern = r"(\w+)@(\w+)";
        let edits = replace_edits(text, pattern, options(false, true), "$2 at $1", None).unwrap();
        assert_eq!(replaced(text, &edits), "host at me");
        let edits = replace_edits("a.b", "a.b", options(false, false), "$1", None).unwrap();
        assert_eq!(replaced("a.b", &edits), "$1");
        let edits = replace_edits("ab", "ab", options(false, true), "[$0]", None).unwrap();
        assert_eq!(replaced("ab", &edits), "[ab]");
    }

    #[test]
    fn a_bad_regex_or_an_empty_term_replaces_nothing() {
        assert_eq!(
            replace_edits("abc", "(", options(false, true), "x", None),
            Err(BadRegex)
        );
        assert_eq!(
            replace_edits("abc", "", options(false, false), "x", None),
            Ok(Vec::new())
        );
    }

    #[test]
    fn ignores_case_unless_asked() {
        assert_eq!(
            found("Foo FOO foo", "foo", false, false),
            [0..3, 4..7, 8..11]
        );
        assert_eq!(found("Foo FOO foo", "foo", true, false), [8..11]);
    }

    #[test]
    fn a_plain_term_matches_its_regex_characters_as_they_are() {
        assert_eq!(found("a.b axb", "a.b", false, false), [0..3]);
        assert_eq!(found("f(x) fx", "(x)", false, false), [1..4]);
    }

    #[test]
    fn a_regex_matches_as_a_regex() {
        assert_eq!(
            found("fo foo fooo", "fo+", false, true),
            [0..2, 3..6, 7..11]
        );
        assert_eq!(found("a.b axb", "a.b", false, true), [0..3, 4..7]);
    }

    #[test]
    fn an_empty_term_finds_nothing() {
        assert_eq!(
            find_ranges("abc", "", options(false, false)),
            Ok(Vec::new())
        );
    }

    #[test]
    fn a_bad_regex_is_an_error_and_says_so() {
        assert_eq!(find_ranges("abc", "(", options(false, true)), Err(BadRegex));
        assert_eq!(count_label("(", None, true), "Invalid regex");
        // A plain term with the same text is fine.
        assert_eq!(found("f(x)", "(", false, false), [1..2]);
    }

    #[test]
    fn a_caret_matches_at_each_line_start() {
        assert_eq!(found("a\na", "^a", false, true), [0..1, 2..3]);
        assert_eq!(found("a;\nb;", ";$", false, true), [1..2, 4..5]);
    }

    #[test]
    fn skips_matches_of_no_width() {
        assert!(found("bbb", "a*", false, true).is_empty());
        assert!(found("abc\ndef", "^", false, true).is_empty());
    }

    #[test]
    fn stops_at_the_cap() {
        let text = "a".repeat(MAX_MATCHES + 5);
        assert_eq!(found(&text, "a", false, false).len(), MAX_MATCHES);
        assert_eq!(count_label("a", Some((None, MAX_MATCHES)), false), "10000+");
        assert_eq!(
            count_label("a", Some((Some(1), MAX_MATCHES)), false),
            "2 of 10000+"
        );
    }

    #[test]
    fn gives_byte_ranges_in_text_with_accents() {
        let text = "tiếng việt, Việt";
        let ranges = found(text, "việt", false, false);
        assert_eq!(ranges.len(), 2);
        for range in ranges {
            assert_eq!(text[range].to_lowercase(), "việt");
        }
    }

    #[test]
    fn counts_and_steps_like_the_terminal_find() {
        assert_eq!(count_label("", Some((Some(0), 3)), false), "");
        assert_eq!(count_label("foo", Some((Some(0), 3)), false), "1 of 3");
        assert_eq!(count_label("foo", Some((None, 0)), false), "No results");
        assert_eq!(step_match(None, 2, 5, true), Some(2));
        assert_eq!(step_match(None, 0, 5, false), Some(4));
        assert_eq!(step_match(Some(4), 0, 5, true), Some(0));
        assert_eq!(step_match(Some(0), 0, 5, false), Some(4));
        assert_eq!(step_match(None, 0, 0, true), None);
    }

    #[test]
    fn the_first_match_is_the_one_at_or_after_the_caret() {
        let matches = [0..3, 4..7, 8..11];
        assert_eq!(first_after(&matches, 0), 0);
        assert_eq!(first_after(&matches, 4), 1);
        assert_eq!(first_after(&matches, 5), 2);
        assert_eq!(first_after(&matches, 9), 0);
        assert_eq!(first_after(&[], 3), 0);
    }
}
