//! The typing facts of the languages added in T-0428 (PHP, HTML, Java, C#, Ruby, Scala, Haskell,
//! OCaml, Julia). The old editor had no rules for them, so these are our own: the usual pairs and
//! comments of each language, and brackets as the blocks that indent. The node kinds come from
//! each grammar; `code_langs_extra_tests.rs` checks that every grammar has them.

use super::code_rules::{AUTO, Closer, NEWLINE, NO_COMMENT, NO_STRING, Pair, Typing, pair};

const CLOSE: &str = ";:.,=}])>";
const BRACKETS: &[(&str, &str)] = &[("(", ")"), ("[", "]"), ("{", "}")];
const SLASHES: &[&str] = &["// "];
const HASH: &[&str] = &["# "];
const SLASH_TOGGLE: Option<(&str, &str)> = Some(("// ", ""));
const HASH_TOGGLE: Option<(&str, &str)> = Some(("# ", ""));

fn opens_brace(line: &str) -> bool {
    line.contains('{')
}

fn opens_square(line: &str) -> bool {
    line.contains('[')
}

fn opens_paren(line: &str) -> bool {
    line.contains('(')
}

const DEDENT: &[Closer] = &[("}", opens_brace), ("]", opens_square), (")", opens_paren)];

/// Brackets and quotes, as most languages have them.
const PAIRS: &[Pair] = &[
    pair("{", "}", AUTO | NEWLINE),
    pair("[", "]", AUTO | NEWLINE),
    pair("(", ")", AUTO | NEWLINE),
    pair("\"", "\"", AUTO | NO_STRING),
    pair("'", "'", AUTO | NO_STRING | NO_COMMENT),
];

/// `PAIRS` with a block comment that closes itself.
const C_PAIRS: &[Pair] = &[
    pair("{", "}", AUTO | NEWLINE),
    pair("[", "]", AUTO | NEWLINE),
    pair("(", ")", AUTO | NEWLINE),
    pair("\"", "\"", AUTO | NO_STRING),
    pair("'", "'", AUTO | NO_STRING | NO_COMMENT),
    pair("/*", " */", AUTO | NO_STRING | NO_COMMENT),
];

/// No `'` pair: Haskell and OCaml use it in names (`x'`) and type variables (`'a`).
const ML_PAIRS: &[Pair] = &[
    pair("{", "}", AUTO | NEWLINE),
    pair("[", "]", AUTO | NEWLINE),
    pair("(", ")", AUTO | NEWLINE),
    pair("\"", "\"", AUTO | NO_STRING),
];

const BASE: Typing = Typing {
    pairs: PAIRS,
    close_before: CLOSE,
    word_chars: "",
    line_comments: &[],
    doc_comment: None,
    hard_tabs: false,
    lists: false,
    jsx: false,
    indent_nodes: &[],
    indent_brackets: BRACKETS,
    indent_after: None,
    string_nodes: &[],
    comment_nodes: &["comment"],
    comment_toggle: None,
    dedent: DEDENT,
};

pub const PHP: Typing = Typing {
    pairs: C_PAIRS,
    word_chars: "$",
    line_comments: &["// ", "# "],
    doc_comment: Some("/**"),
    string_nodes: &["string", "encapsed_string", "heredoc", "nowdoc"],
    comment_toggle: SLASH_TOGGLE,
    ..BASE
};

pub const HTML: Typing = Typing {
    pairs: &[
        pair("\"", "\"", AUTO | NO_STRING | NO_COMMENT),
        pair("'", "'", AUTO | NO_STRING | NO_COMMENT),
        pair("<!--", " -->", AUTO | NO_STRING | NO_COMMENT),
    ],
    close_before: ">",
    word_chars: "-",
    indent_brackets: &[],
    indent_nodes: &[("element", "")],
    string_nodes: &["quoted_attribute_value"],
    comment_toggle: Some(("<!-- ", " -->")),
    dedent: &[],
    ..BASE
};

pub const JAVA: Typing = Typing {
    pairs: C_PAIRS,
    line_comments: SLASHES,
    doc_comment: Some("/**"),
    string_nodes: &["string_literal", "character_literal"],
    comment_nodes: &["line_comment", "block_comment"],
    comment_toggle: SLASH_TOGGLE,
    ..BASE
};

pub const C_SHARP: Typing = Typing {
    pairs: C_PAIRS,
    line_comments: &["/// ", "// "],
    doc_comment: Some("/*"),
    string_nodes: &[
        "string_literal",
        "verbatim_string_literal",
        "raw_string_literal",
        "character_literal",
    ],
    comment_toggle: SLASH_TOGGLE,
    ..BASE
};

pub const RUBY: Typing = Typing {
    word_chars: "?!@$",
    line_comments: HASH,
    string_nodes: &["string", "heredoc_body"],
    comment_toggle: HASH_TOGGLE,
    ..BASE
};

pub const SCALA: Typing = Typing {
    pairs: C_PAIRS,
    line_comments: SLASHES,
    doc_comment: Some("/**"),
    string_nodes: &["string", "character_literal"],
    comment_nodes: &["comment", "block_comment"],
    comment_toggle: SLASH_TOGGLE,
    ..BASE
};

pub const HASKELL: Typing = Typing {
    pairs: ML_PAIRS,
    word_chars: "'",
    line_comments: &["-- "],
    string_nodes: &["string", "char"],
    comment_nodes: &["comment", "haddock"],
    comment_toggle: Some(("-- ", "")),
    ..BASE
};

pub const OCAML: Typing = Typing {
    pairs: &[
        pair("{", "}", AUTO | NEWLINE),
        pair("[", "]", AUTO | NEWLINE),
        pair("(", ")", AUTO | NEWLINE),
        pair("\"", "\"", AUTO | NO_STRING),
        pair("(*", " *)", AUTO | NO_STRING | NO_COMMENT),
    ],
    word_chars: "'",
    string_nodes: &["string", "quoted_string", "character"],
    comment_toggle: Some(("(* ", " *)")),
    ..BASE
};

pub const JULIA: Typing = Typing {
    line_comments: HASH,
    string_nodes: &["string_literal", "command_literal", "character_literal"],
    comment_nodes: &["line_comment", "block_comment"],
    comment_toggle: HASH_TOGGLE,
    ..BASE
};

#[cfg(test)]
#[path = "code_langs_extra_tests.rs"]
mod tests;
