//! What the syntax at the cursor says about the name to look up (T-0434): a call, a class, and
//! for PHP the class a member belongs to. Pure: the app runs it on the buffer's tree, the daemon
//! then finds the definition with the answer. The types are in `lookup_base.rs`, the PHP rules
//! in `lookup_php.rs`.

use std::ops::Range;

use tree_sitter::{Node, Tree};

use crate::languages::Lang;
pub use crate::lookup_base::{Lookup, Want};
use crate::lookup_base::{after, prev_word};
use crate::lookup_php::php_rules;

/// The lookup for the word at `word` (the cursor is at `at`, inside it). For a PHP include
/// string the rules widen the word to the whole path.
pub fn lookup_at(
    lang: &'static Lang,
    tree: &Tree,
    text: &str,
    at: usize,
    word: Range<usize>,
) -> Lookup {
    let mut lookup = Lookup {
        name: text.get(word.clone()).unwrap_or("").to_string(),
        want: Want::Any,
        class: None,
        self_class: None,
        call: None,
        prop: None,
    };
    let node = tree
        .root_node()
        .descendant_for_byte_range(word.start, word.end);
    lookup.want = generic_want(text, &word, node);
    if let (true, Some(node)) = (lang.name == "PHP", node) {
        php_rules(tree, text, at, &word, node, &mut lookup);
    }
    lookup
}

const TYPE_NODES: [&str; 6] = [
    "type_identifier",
    "named_type",
    "base_clause",
    "class_interface_clause",
    "generic_type",
    "user_type",
];

/// A type position: the name is a type or a base class (`new Foo` is found by its keyword).
fn in_type_position(node: Node) -> bool {
    let mut current = Some(node);
    for _ in 0..3 {
        let Some(this) = current else { return false };
        if TYPE_NODES.contains(&this.kind()) || this.kind().ends_with("_type") {
            return true;
        }
        current = this.parent();
    }
    false
}

/// The rule every language shares: a call, a class position, or neither.
fn generic_want(text: &str, word: &Range<usize>, node: Option<Node>) -> Want {
    match prev_word(text, word.start) {
        "new" | "extends" | "implements" | "instanceof" => return Want::Class,
        "function" | "fn" | "def" | "func" | "class" | "interface" | "trait" | "enum"
        | "struct" | "type" | "namespace" => return Want::Any,
        _ => {}
    }
    if node.is_some_and(in_type_position) {
        return Want::Class;
    }
    if after(text, word.end).starts_with('(') {
        Want::Callable
    } else {
        Want::Any
    }
}

#[cfg(test)]
#[path = "lookup_tests.rs"]
mod tests;
