#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::git::languages::LANGS;
use crate::text_view::code_langs::typing_for;

const ADDED: [&str; 10] = [
    "C#",
    "Haskell",
    "HTML",
    "Java",
    "Julia",
    "OCaml",
    "OCaml Interface",
    "PHP",
    "Ruby",
    "Scala",
];

/// A wrong kind would never match, so strings and comments would lose their rules quietly.
#[test]
fn the_added_languages_name_node_kinds_their_grammar_has() {
    let mut problems = Vec::new();
    for name in ADDED {
        let lang = LANGS
            .iter()
            .find(|lang| lang.name == name)
            .unwrap_or_else(|| panic!("{name}: not in LANGS"));
        let typing = typing_for(name).unwrap_or_else(|| panic!("{name}: no typing facts"));
        let grammar = (lang.grammar)();
        let kinds = typing
            .string_nodes
            .iter()
            .chain(typing.comment_nodes)
            .chain(typing.indent_nodes.iter().map(|(kind, _)| kind));
        for kind in kinds {
            if grammar.id_for_node_kind(kind, true) == 0 {
                problems.push(format!("{name}: no node kind {kind}"));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
