//! The match rule of every text search (T-0432): the find bar of the editor and the search in
//! files of the daemon use it, so a term finds the same text in both. Byte ranges of a term in a
//! text, plain or as a regular expression, with or without Match case and Whole word; and the
//! text that goes in the place of each match on a replace.

use std::ops::Range;

use regex::{Regex, RegexBuilder};

/// More matches than this are not drawn or counted in one text.
pub const MAX_MATCHES: usize = 10_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadRegex;

/// The switches of a search.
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
        // `$` also before the `\r` of a Windows line end. Only for a regex: plain text has no
        // `$`, and the file search keeps the matcher it was measured with.
        .crlf(options.regex)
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

/// Whether the match at `range` counts: a match of no width (such as `^`) has nothing to draw,
/// and Whole word wants word edges.
fn counts(text: &str, range: &Range<usize>, options: FindOptions) -> bool {
    !range.is_empty() && (!options.whole_word || at_word_edges(text, range))
}

/// Whether `term` can be searched for: false only for a regex that does not parse.
pub fn is_valid(term: &str, options: FindOptions) -> bool {
    matcher(term, options).is_ok()
}

/// A term compiled once, for a search over many texts (T-0438 B-E7).
pub struct Matcher {
    regex: Regex,
    options: FindOptions,
}

impl Matcher {
    /// None for an empty term: it finds nothing.
    pub fn new(term: &str, options: FindOptions) -> Result<Option<Matcher>, BadRegex> {
        if term.is_empty() {
            return Ok(None);
        }
        Ok(Some(Matcher {
            regex: matcher(term, options)?,
            options,
        }))
    }

    /// The ranges of the term in `text`, in order, `MAX_MATCHES` at most.
    pub fn find_ranges(&self, text: &str) -> Vec<Range<usize>> {
        self.regex
            .find_iter(text)
            .map(|found| found.range())
            .filter(|range| counts(text, range, self.options))
            .take(MAX_MATCHES)
            .collect()
    }
}

/// The ranges of `term` in `text`, in order, `MAX_MATCHES` at most. An empty term finds nothing.
pub fn find_ranges(
    text: &str,
    term: &str,
    options: FindOptions,
) -> Result<Vec<Range<usize>>, BadRegex> {
    Ok(match Matcher::new(term, options)? {
        Some(found) => found.find_ranges(text),
        None => Vec::new(),
    })
}

/// `with` in the letter case of `found`: all upper case, all lower case, or a first upper-case
/// letter. Any other mix of cases leaves `with` as it was typed.
pub fn preserve_case(found: &str, with: &str) -> String {
    let mut letters = found.chars().filter(|c| c.is_alphabetic()).peekable();
    if letters.peek().is_none() {
        return with.to_owned();
    }
    if found.chars().all(|c| !c.is_lowercase()) {
        return with.to_uppercase();
    }
    if found.chars().all(|c| !c.is_uppercase()) {
        return with.to_lowercase();
    }
    let mut chars = with.chars();
    match (found.chars().next(), chars.next()) {
        (Some(first), Some(head)) if first.is_uppercase() => {
            head.to_uppercase().chain(chars).collect()
        }
        _ => with.to_owned(),
    }
}

/// `with` where each `$1` is `${1}`: the regex crate reads `$1Id` as a group named `1Id`, but
/// users mean group 1 followed by `Id`, as in other editors.
fn numbered_groups(with: &str) -> String {
    let mut out = String::with_capacity(with.len());
    let mut chars = with.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c != '$' {
            continue;
        }
        if chars.peek() == Some(&'$') {
            chars.next();
            out.push('$');
            continue;
        }
        let mut digits = String::new();
        while let Some(d) = chars.next_if(char::is_ascii_digit) {
            digits.push(d);
        }
        if !digits.is_empty() {
            out.push('{');
            out.push_str(&digits);
            out.push('}');
        }
    }
    out
}

/// What a replace puts in the place of every match of `term` in `text`, front to back. With
/// Regex on, `with` may name groups (`$1`, `$0`, `${name}`); else it goes in as it is.
/// `keep_case` gives a plain replacement the letter case of each match.
pub fn replacements(
    text: &str,
    term: &str,
    options: FindOptions,
    with: &str,
    keep_case: bool,
) -> Result<Vec<(Range<usize>, String)>, BadRegex> {
    if term.is_empty() {
        return Ok(Vec::new());
    }
    let found = matcher(term, options)?;
    let with_groups = numbered_groups(with);
    let mut out = Vec::new();
    for groups in found.captures_iter(text) {
        let Some(range) = groups.get(0).map(|whole| whole.range()) else {
            continue;
        };
        if !counts(text, &range, options) {
            continue;
        }
        let mut new = String::new();
        if options.regex {
            groups.expand(&with_groups, &mut new);
        } else if keep_case {
            new = preserve_case(&text[range.clone()], with);
        } else {
            new.push_str(with);
        }
        out.push((range, new));
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;

    const PLAIN: FindOptions = FindOptions {
        match_case: false,
        whole_word: false,
        regex: false,
    };

    fn replaced(text: &str, term: &str, options: FindOptions, with: &str, keep: bool) -> String {
        let mut out = text.to_owned();
        let all = replacements(text, term, options, with, keep).unwrap_or_default();
        for (range, new) in all.into_iter().rev() {
            out.replace_range(range, &new);
        }
        out
    }

    /// T-0441: `foo$` found nothing in a file with Windows line ends.
    #[test]
    fn a_regex_line_end_is_also_before_a_windows_line_end() {
        let regex = FindOptions {
            regex: true,
            ..PLAIN
        };
        assert_eq!(
            find_ranges("a foo\r\nb foo\n", "foo$", regex),
            Ok(vec![2..5, 9..12])
        );
    }

    #[test]
    fn finds_by_case_word_and_regex() {
        assert_eq!(find_ranges("Foo foo", "foo", PLAIN), Ok(vec![0..3, 4..7]));
        let case = FindOptions {
            match_case: true,
            ..PLAIN
        };
        assert_eq!(find_ranges("Foo foo", "foo", case), Ok(vec![4..7]));
        let word = FindOptions {
            whole_word: true,
            ..PLAIN
        };
        assert_eq!(find_ranges("cat concat", "cat", word), Ok(vec![0..3]));
        let regex = FindOptions {
            regex: true,
            ..PLAIN
        };
        assert_eq!(find_ranges("a\na", "^a", regex), Ok(vec![0..1, 2..3]));
        assert_eq!(find_ranges("abc", "(", regex), Err(BadRegex));
        assert!(!is_valid("(", regex));
        assert!(is_valid("(", PLAIN));
    }

    #[test]
    fn a_kept_matcher_finds_what_find_ranges_finds() {
        let word = FindOptions {
            whole_word: true,
            ..PLAIN
        };
        let text = "cat concat Cat\ncat";
        let kept = Matcher::new("cat", word).unwrap().unwrap();
        let want = find_ranges(text, "cat", word).unwrap();
        assert_eq!(kept.find_ranges(text), want);
        assert_eq!(kept.find_ranges("dog"), Vec::<Range<usize>>::new());
        assert!(Matcher::new("", word).unwrap().is_none());
        let regex = FindOptions {
            regex: true,
            ..PLAIN
        };
        assert!(Matcher::new("(", regex).is_err());
    }

    #[test]
    fn keeps_the_case_of_each_match() {
        assert_eq!(preserve_case("foo", "Bar"), "bar");
        assert_eq!(preserve_case("Foo", "bar"), "Bar");
        assert_eq!(preserve_case("FOO", "bar"), "BAR");
        assert_eq!(preserve_case("fOo", "bAr"), "bAr");
        assert_eq!(preserve_case("123", "bAr"), "bAr");
        assert_eq!(
            replaced("foo Foo FOO", "foo", PLAIN, "bar", true),
            "bar Bar BAR"
        );
        assert_eq!(
            replaced("foo Foo FOO", "foo", PLAIN, "bar", false),
            "bar bar bar"
        );
    }

    #[test]
    fn a_regex_replacement_names_its_groups() {
        let regex = FindOptions {
            regex: true,
            match_case: true,
            whole_word: false,
        };
        assert_eq!(
            replaced("user_id", r"(\w+)_id", regex, "${1}Id", false),
            "userId"
        );
        assert_eq!(
            replaced("user_id", r"(\w+)_id", regex, "$1Id", false),
            "userId"
        );
        assert_eq!(replaced("ab", "(a)b", regex, "$$1x$10", false), "$1x");
        assert_eq!(replaced("a.b", "a.b", PLAIN, "$1", false), "$1");
        assert_eq!(replaced("abc", "", PLAIN, "x", false), "abc");
    }
}
