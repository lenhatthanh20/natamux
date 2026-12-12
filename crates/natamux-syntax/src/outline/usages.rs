//! Which whole-word matches of a name in one file are usages by syntax (T-0443). The daemon
//! finds the files that hold the word, parses them and asks this for the places. The declaration
//! itself and the receiver's class are not decided here.

use std::ops::Range;

use tree_sitter::{Node, Tree};

use crate::definitions::Kind;
use crate::languages::Lang;
use crate::lookup_base::is_word;
use crate::lookup_php::{bare_constant, class_position, doc_type_at, use_type, written_name};
use crate::php_types::{first_named, last_named};

pub struct Target<'a> {
    pub name: &'a str,
    pub kind: Kind,
}

/// The whole-word matches of `target.name` in `text` that are usages by syntax, as byte ranges in
/// source order. Case matters, but not for a PHP class or function. A match inside a string or a
/// comment is never one (a PHP class in a doc tag is). The declaration is not removed here.
pub fn usages_in(
    lang: &'static Lang,
    tree: &Tree,
    text: &str,
    target: &Target,
) -> Vec<Range<usize>> {
    let php = lang.name == "PHP";
    let fold = php && matches!(target.kind, Kind::Class | Kind::Function);
    let (hay, needle) = if fold {
        (text.to_ascii_lowercase(), target.name.to_ascii_lowercase())
    } else {
        (text.to_string(), target.name.to_string())
    };
    if needle.is_empty() {
        return Vec::new();
    }
    let bytes = text.as_bytes();
    let word = |at: Option<&u8>| at.is_some_and(|byte| is_word(*byte) || *byte >= 0x80);
    let mut found = Vec::new();
    for (start, _) in hay.match_indices(&needle) {
        let end = start + needle.len();
        let before = start.checked_sub(1).and_then(|at| bytes.get(at));
        if word(before) || word(bytes.get(end)) {
            continue;
        }
        let range = start..end;
        let Some(node) = tree
            .root_node()
            .descendant_for_byte_range(range.start, range.end)
        else {
            continue;
        };
        let fits = if php {
            php_fits(text, target.kind, node, &range)
        } else {
            node.byte_range() == range && node.kind().contains("identifier")
        };
        if fits {
            found.push(range);
        }
    }
    found
}

fn php_fits(text: &str, kind: Kind, node: Node, range: &Range<usize>) -> bool {
    if node.kind() == "comment" {
        return kind == Kind::Class
            && doc_type_at(text, node.byte_range(), range.start)
                .is_some_and(|run| run.end == range.end);
    }
    if node.byte_range() != *range || node.kind() != "name" {
        return false;
    }
    let Some(parent) = node.parent() else {
        return false;
    };
    let written = written_name(node);
    // The last part of a qualified name is the name; the parts before it are namespaces.
    let last = written.end_byte() == node.end_byte();
    let named = |field: &str| {
        parent
            .child_by_field_name(field)
            .is_some_and(|child| child.byte_range() == node.byte_range())
    };
    let kind_of = parent.kind();
    match kind {
        Kind::Function => last && (is_call_of(written) || in_use(written, "function")),
        Kind::Method => {
            matches!(
                kind_of,
                "member_call_expression"
                    | "nullsafe_member_call_expression"
                    | "scoped_call_expression"
            ) && named("name")
        }
        Kind::Property => {
            (matches!(
                kind_of,
                "member_access_expression" | "nullsafe_member_access_expression"
            ) && named("name"))
                || is_static_property(node, parent)
        }
        Kind::Const => {
            (kind_of == "class_constant_access_expression"
                && last_named(parent) == Some(node)
                && first_named(parent) != Some(node))
                || bare_constant(node, text)
                || (last && in_use(written, "const"))
        }
        Kind::Class => last && class_position(written, text),
        Kind::File => false,
        Kind::Other => true,
    }
}

/// `f(...)`: the written name is the function of a call.
fn is_call_of(written: Node) -> bool {
    written.parent().is_some_and(|parent| {
        parent.kind() == "function_call_expression"
            && parent
                .child_by_field_name("function")
                .is_some_and(|function| function.byte_range() == written.byte_range())
    })
}

/// A name of `use function ...` or `use const ...`.
fn in_use(written: Node, what: &str) -> bool {
    written.parent().is_some_and(|clause| {
        clause.kind() == "namespace_use_clause" && use_type(clause) == Some(what)
    })
}

/// `Foo::$prop`: the name inside the variable that is the property of a static access.
fn is_static_property(node: Node, parent: Node) -> bool {
    parent.kind() == "variable_name"
        && parent.parent().is_some_and(|grand| {
            grand.kind() == "scoped_property_access_expression" && last_named(grand) == Some(parent)
        })
        && node.kind() == "name"
}

#[cfg(test)]
#[path = "usages_tests.rs"]
mod tests;
