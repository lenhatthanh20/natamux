//! The definitions of a file: one per outline item that has a name (T-0434). The symbol index
//! stores them per file; the node kind of each outline item says what it defines.

use std::cell::RefCell;

use tree_sitter::{Node, Parser, Tree};

use crate::languages::Lang;
use crate::outline::{OutlineItem, outline, outline_in};
use crate::php_facts::{PhpFacts, php_facts};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Class,
    Function,
    Method,
    Const,
    Other,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Class => "class",
            Kind::Function => "function",
            Kind::Method => "method",
            Kind::Const => "const",
            Kind::Other => "other",
        }
    }

    pub fn parse(text: &str) -> Kind {
        match text {
            "class" => Kind::Class,
            "function" => Kind::Function,
            "method" => Kind::Method,
            "const" => Kind::Const,
            _ => Kind::Other,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Definition {
    /// The last `@title` part of the item.
    pub name: String,
    pub kind: Kind,
    /// The name of the nearest enclosing class item.
    pub container: Option<String>,
    /// The item's shown text.
    pub text: String,
    /// 0-based.
    pub row: u32,
    /// In chars.
    pub column: u32,
}

const INDEXED: [&str; 11] = [
    "C",
    "C#",
    "C++",
    "Go",
    "Java",
    "JavaScript",
    "PHP",
    "Python",
    "Rust",
    "TSX",
    "TypeScript",
];

pub fn is_indexed(lang: &Lang) -> bool {
    INDEXED.contains(&lang.name)
}

/// What an `@entry` node kind stands for.
enum Role {
    Class,
    /// A function that becomes a method inside a class item.
    Function,
    /// Always a method.
    Method,
    Const,
    /// Rust `impl`: no definition, but its functions are methods of its type.
    Impl,
    Other,
}

fn role_of_kind(kind: &str) -> Option<Role> {
    Some(match kind {
        "class_declaration"
        | "interface_declaration"
        | "trait_declaration"
        | "enum_declaration"
        | "abstract_class_declaration"
        | "class_definition"
        | "class_specifier"
        | "struct_specifier"
        | "union_specifier"
        | "enum_specifier"
        | "struct_declaration"
        | "record_declaration"
        | "trait_item"
        | "struct_item"
        | "enum_item"
        | "union_item"
        | "type_item"
        | "type_spec"
        | "type_alias_declaration"
        | "type_definition" => Role::Class,
        "function_definition"
        | "function_declaration"
        | "generator_function_declaration"
        | "function_item"
        | "function_signature_item"
        | "preproc_function_def" => Role::Function,
        "method_declaration" | "method_definition" | "constructor_declaration" => Role::Method,
        "const_item" | "static_item" | "const_spec" | "enumerator" | "enum_variant"
        | "preproc_def" => Role::Const,
        "impl_item" => Role::Impl,
        _ => return None,
    })
}

/// The role of the item whose `@entry` node spans `range`. Nodes with the same range stack up
/// (a statement and its only child), so the first one with a known kind wins.
fn role_at(tree: &Tree, range: &std::ops::Range<usize>) -> Role {
    let mut node = tree
        .root_node()
        .descendant_for_byte_range(range.start, range.end);
    while let Some(current) = node {
        if current.byte_range() != *range {
            break;
        }
        if current.kind() == "variable_declarator" {
            return if holds_function(current) {
                Role::Function
            } else {
                Role::Const
            };
        }
        if let Some(role) = role_of_kind(current.kind()) {
            return role;
        }
        node = current.parent();
    }
    Role::Other
}

/// `const load = () => {}`: a name for a function.
fn holds_function(declarator: Node) -> bool {
    declarator
        .child_by_field_name("value")
        .is_some_and(|value| value.kind().contains("function"))
}

/// An item around the next ones: where it ends, and the class name it gives its members.
struct Enclosing {
    end: usize,
    class: Option<String>,
}

pub fn definitions(lang: &'static Lang, tree: &Tree, text: &str) -> Vec<Definition> {
    if !is_indexed(lang) {
        return Vec::new();
    }
    definitions_of(tree, text, outline(lang, tree, text))
}

/// More places than this and the whole outline is cheaper than one query per place.
const MOST_PLACES: usize = 32;

/// The definitions of `name` (and the items around them): the outline is read only where the
/// name is written, not over the whole file. Other names may come along; callers filter.
pub fn definitions_named(
    lang: &'static Lang,
    tree: &Tree,
    text: &str,
    name: &str,
) -> Vec<Definition> {
    if !is_indexed(lang) {
        return Vec::new();
    }
    let places: Vec<_> = text
        .match_indices(name)
        .take(MOST_PLACES + 1)
        .map(|(at, found)| at..at + found.len())
        .collect();
    if name.is_empty() || places.len() > MOST_PLACES {
        return definitions(lang, tree, text);
    }
    let mut items: Vec<OutlineItem> = places
        .into_iter()
        .flat_map(|range| outline_in(lang, tree, text, Some(range)))
        .collect();
    items.sort_by_key(|item| (item.range.start, std::cmp::Reverse(item.range.end)));
    items.dedup_by(|later, earlier| later.range == earlier.range);
    definitions_of(tree, text, items)
}

fn definitions_of(tree: &Tree, text: &str, items: Vec<OutlineItem>) -> Vec<Definition> {
    let lines = line_starts(text);
    let mut stack: Vec<Enclosing> = Vec::new();
    let mut found = Vec::new();
    for item in items {
        while stack.last().is_some_and(|top| top.end <= item.range.start) {
            stack.pop();
        }
        let role = role_at(tree, &item.range);
        let Some((name, start)) = name_of(&item, text) else {
            continue;
        };
        let class_name = matches!(role, Role::Class | Role::Impl).then(|| name.clone());
        let container = stack.iter().rev().find_map(|top| top.class.clone());
        let in_class = stack.last().is_some_and(|top| top.class.is_some());
        stack.push(Enclosing {
            end: item.range.end,
            class: class_name,
        });
        let kind = match role {
            Role::Impl => continue,
            Role::Class => Kind::Class,
            Role::Function if in_class => Kind::Method,
            Role::Function => Kind::Function,
            Role::Method => Kind::Method,
            Role::Const => Kind::Const,
            Role::Other => Kind::Other,
        };
        let (row, column) = position(text, &lines, start);
        found.push(Definition {
            name,
            kind,
            container,
            text: item.text,
            row,
            column,
        });
    }
    found
}

/// The last name of the item and the byte where it starts in the text.
fn name_of(item: &OutlineItem, text: &str) -> Option<(String, usize)> {
    let name = item.text.get(item.names.last()?.clone())?;
    // The name is one node, so it ends where the selection ends and has no gap inside.
    let start = item.selection.end.checked_sub(name.len())?;
    (text.get(start..item.selection.end) == Some(name)).then(|| (name.to_string(), start))
}

fn line_starts(text: &str) -> Vec<usize> {
    std::iter::once(0)
        .chain(text.match_indices('\n').map(|(at, _)| at + 1))
        .collect()
}

fn position(text: &str, lines: &[usize], at: usize) -> (u32, u32) {
    let row = lines
        .partition_point(|start| *start <= at)
        .saturating_sub(1);
    let from = lines.get(row).copied().unwrap_or(0);
    let column = text.get(from..at).map_or(0, |part| part.chars().count());
    (row as u32, column as u32)
}

thread_local! {
    // One parser per index thread: making one per file costs more than the parse of a small file.
    static PARSER: RefCell<Parser> = RefCell::new(Parser::new());
}

/// Parses `text` as `lang` and reads its definitions, and its PHP facts for a PHP file: what the
/// daemon's index stores per file. None when the grammar does not load or the parse fails.
pub fn index_text(lang: &'static Lang, text: &str) -> Option<(Vec<Definition>, Option<PhpFacts>)> {
    let tree = PARSER.with(|cell| {
        let mut parser = cell.borrow_mut();
        parser.set_language(&(lang.grammar)()).ok()?;
        parser.parse(text, None)
    })?;
    let facts = (lang.name == "PHP").then(|| php_facts(&tree, text));
    Some((definitions(lang, &tree, text), facts))
}

#[cfg(test)]
#[path = "definitions_tests.rs"]
mod tests;
