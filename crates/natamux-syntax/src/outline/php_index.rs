//! The PHP names the outline does not list but the symbol index and Go to Definition need
//! (T-0443): properties, promoted constructor parameters, class constants, enum cases, global
//! `const` and `define('X', ...)`. A plain walk of the tree, as `php_facts` does.

use tree_sitter::{Node, Tree};

use crate::php_facts::{kids, node_text};
use crate::php_types::{CLASS_KINDS, FUNCTION_KINDS, first_named};

/// A member row before it has a row and column. `start` is the byte where the name starts (after
/// the `$` of a property).
pub(crate) struct Member {
    pub name: String,
    /// A property; else a constant.
    pub property: bool,
    /// The short name of the class that holds it.
    pub container: Option<String>,
    pub text: String,
    pub start: usize,
}

pub(crate) fn php_members(tree: &Tree, text: &str) -> Vec<Member> {
    let mut found = Vec::new();
    // Most of a tree is function bodies and statements. Only a `define` call can make a name
    // there, so a file without the word skips them: the index build walks every PHP file.
    let bodies = text.contains("define");
    walk(tree.root_node(), text, None, bodies, &mut found);
    found
}

fn walk(node: Node, text: &str, class: Option<&str>, bodies: bool, out: &mut Vec<Member>) {
    for child in kids(node) {
        match child.kind() {
            kind if CLASS_KINDS.contains(&kind) => {
                let name = child
                    .child_by_field_name("name")
                    .map(|name| node_text(name, text));
                walk(child, text, name.or(class), bodies, out);
            }
            // Promoted parameters are in the parameter list, not in the body.
            kind if !bodies && FUNCTION_KINDS.contains(&kind) => {
                if let Some(params) = child.child_by_field_name("parameters") {
                    walk(params, text, class, bodies, out);
                }
            }
            "expression_statement" if !bodies => {}
            "property_declaration" => properties(child, text, class, out),
            "property_promotion_parameter" => promoted(child, text, class, out),
            "const_declaration" => constants(child, text, class, out),
            "enum_case" => enum_case(child, text, class, out),
            "function_call_expression" => {
                define(child, text, out);
                walk(child, text, class, bodies, out);
            }
            _ => walk(child, text, class, bodies, out),
        }
    }
}

/// The `name` node inside a `$name` variable, with its text.
fn variable_name<'t>(var: Node<'t>, text: &str) -> Option<(Node<'t>, String)> {
    let name = kids(var).into_iter().find(|kid| kid.kind() == "name")?;
    Some((name, node_text(name, text).to_string()))
}

fn properties(node: Node, text: &str, class: Option<&str>, out: &mut Vec<Member>) {
    let elements: Vec<Node> = kids(node)
        .into_iter()
        .filter(|kid| kid.kind() == "property_element")
        .collect();
    let Some(first) = elements.first() else {
        return;
    };
    let head = text
        .get(node.start_byte()..first.start_byte())
        .unwrap_or("")
        .trim();
    for element in &elements {
        let var = kids(*element)
            .into_iter()
            .find(|kid| kid.kind() == "variable_name");
        let Some((name_node, name)) = var.and_then(|var| variable_name(var, text)) else {
            continue;
        };
        out.push(Member {
            text: format!("{head} ${name}").trim().to_string(),
            name,
            property: true,
            container: class.map(str::to_string),
            start: name_node.start_byte(),
        });
    }
}

fn promoted(node: Node, text: &str, class: Option<&str>, out: &mut Vec<Member>) {
    let Some((name_node, name)) = node
        .child_by_field_name("name")
        .and_then(|var| variable_name(var, text))
    else {
        return;
    };
    let shown = node_text(node, text).split('=').next().unwrap_or("").trim();
    out.push(Member {
        name,
        property: true,
        container: class.map(str::to_string),
        text: shown.to_string(),
        start: name_node.start_byte(),
    });
}

fn constants(node: Node, text: &str, class: Option<&str>, out: &mut Vec<Member>) {
    let elements: Vec<Node> = kids(node)
        .into_iter()
        .filter(|kid| kid.kind() == "const_element")
        .collect();
    let Some(first) = elements.first() else {
        return;
    };
    let head = text
        .get(node.start_byte()..first.start_byte())
        .unwrap_or("")
        .trim();
    for element in &elements {
        let Some(name) = kids(*element).into_iter().find(|kid| kid.kind() == "name") else {
            continue;
        };
        let name_text = node_text(name, text);
        out.push(Member {
            name: name_text.to_string(),
            property: false,
            container: class.map(str::to_string),
            text: format!("{head} {name_text}"),
            start: name.start_byte(),
        });
    }
}

fn enum_case(node: Node, text: &str, class: Option<&str>, out: &mut Vec<Member>) {
    let Some(name) = node.child_by_field_name("name") else {
        return;
    };
    let name_text = node_text(name, text);
    out.push(Member {
        name: name_text.to_string(),
        property: false,
        container: class.map(str::to_string),
        text: format!("case {name_text}"),
        start: name.start_byte(),
    });
}

/// `define('NAME', ...)` with a plain string.
fn define(call: Node, text: &str, out: &mut Vec<Member>) {
    let Some(function) = call.child_by_field_name("function") else {
        return;
    };
    if !node_text(function, text)
        .trim_start_matches('\\')
        .eq_ignore_ascii_case("define")
    {
        return;
    }
    let Some(first) = call.child_by_field_name("arguments").and_then(first_named) else {
        return;
    };
    let value = if first.kind() == "argument" {
        first_named(first)
    } else {
        Some(first)
    };
    let Some(value) = value.filter(|value| matches!(value.kind(), "string" | "encapsed_string"))
    else {
        return;
    };
    let raw = node_text(value, text);
    let name = if raw.starts_with(['\'', '"']) {
        raw.get(1..raw.len().saturating_sub(1)).unwrap_or("")
    } else {
        ""
    };
    if name.is_empty() || name.contains(['$', '{', '\\', '\'', '"']) {
        return;
    }
    out.push(Member {
        name: name.to_string(),
        property: false,
        container: None,
        text: format!("define('{name}')"),
        start: value.start_byte() + 1,
    });
}

#[cfg(test)]
#[path = "php_index_tests.rs"]
mod tests;
