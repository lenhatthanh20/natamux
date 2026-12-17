//! T-0445 P3: the query of the occurrence marks, and the whole-word filter.

use super::*;

fn word(text: &str) -> Option<Query> {
    Some(Query {
        text: text.to_owned(),
        word: true,
    })
}

#[test]
fn the_caret_takes_the_word_it_is_in_or_directly_after() {
    let text = "let foo = bar(foo);";
    assert_eq!(query_at(text, 4..4, ""), word("foo"), "at the start");
    assert_eq!(query_at(text, 5..5, ""), word("foo"), "inside");
    assert_eq!(
        query_at(text, 7..7, ""),
        word("foo"),
        "after, before a space"
    );
    assert_eq!(query_at(text, 13..13, ""), word("bar"), "after, before `(`");
    assert_eq!(query_at(text, 17..17, ""), word("foo"), "after, before `)`");
}

#[test]
fn no_word_at_the_caret_is_no_query() {
    let text = "a  = (b);\n\nxy";
    assert_eq!(query_at(text, 2..2, ""), None, "white space");
    assert_eq!(query_at(text, 4..4, ""), None, "after `=`");
    assert_eq!(query_at(text, 8..8, ""), None, "between `)` and `;`");
    assert_eq!(query_at(text, 10..10, ""), None, "an empty line");
    assert_eq!(query_at("", 0..0, ""), None, "an empty text");
}

#[test]
fn a_word_of_one_char_is_no_query() {
    assert_eq!(query_at("a = ab", 0..0, ""), None);
    assert_eq!(query_at("a = ab", 1..1, ""), None);
    assert_eq!(query_at("a = ab", 5..5, ""), word("ab"));
    assert_eq!(query_at("é = éé", 0..0, ""), None, "one char of two bytes");
}

#[test]
fn the_word_follows_the_word_chars_of_the_language() {
    assert_eq!(query_at("$foo;", 2..2, ""), word("foo"));
    assert_eq!(query_at("$foo;", 2..2, "$"), word("$foo"));
}

#[test]
fn a_selection_wins_over_the_caret_word() {
    let text = "foobar foo\nx";
    let selected = |text: &str| {
        Some(Query {
            text: text.to_owned(),
            word: false,
        })
    };
    assert_eq!(query_at(text, 0..3, ""), selected("foo"));
    assert_eq!(
        query_at(text, 3..4, ""),
        selected("b"),
        "one char is enough"
    );
    assert_eq!(query_at(text, 6..7, ""), None, "a blank selection");
    assert_eq!(query_at(text, 7..12, ""), None, "more than one line");
}

#[test]
fn a_caret_word_matches_whole_words_in_the_same_case() {
    let text = "foo foobar a_foo Foo (foo) foo";
    let query = word("foo").unwrap();
    assert_eq!(find_query(text, &query, ""), vec![0..3, 22..25, 27..30]);
    assert_eq!(
        find_query("$foo foo", &query, "$"),
        vec![5..8],
        "`$` is a word char here"
    );
}

#[test]
fn a_selection_matches_as_before() {
    let query = Query {
        text: "foo".to_owned(),
        word: false,
    };
    assert_eq!(
        find_query("foo foobar Foo", &query, ""),
        vec![0..3, 4..7, 11..14]
    );
}

/// T-0469 C4: 2,000 places show, one more shows none.
#[test]
fn more_than_the_most_places_give_no_marks() {
    let query = word("foo").unwrap();
    let text = |count: usize| "foo ".repeat(count);
    assert_eq!(find_marks(&text(MAX_MARKS), &query, "").len(), MAX_MARKS);
    assert!(find_marks(&text(MAX_MARKS + 1), &query, "").is_empty());
}
