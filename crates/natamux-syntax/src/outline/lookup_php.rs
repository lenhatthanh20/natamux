//! The PHP rules of a lookup (T-0434, new rules in T-0443): what the syntax around the name at
//! the cursor says about the class, the member or the file it points at. Node kinds that the
//! grammar may name otherwise fall back to "no rule", so the lookup then answers by name alone.

use std::ops::Range;

use tree_sitter::{Node, Tree};

use crate::lookup_base::{Lookup, Want, after};
use crate::php_facts::{kids, node_text, pick_type};
use crate::php_types::{
    FUNCTION_KINDS, Php, Typed, ancestor, first_named, last_named, variable_type,
};

const INCLUDES: [&str; 4] = [
    "include_expression",
    "include_once_expression",
    "require_expression",
    "require_once_expression",
];

const DOC_TAGS: [&str; 4] = ["@var", "@param", "@return", "@throws"];

pub(crate) fn php_rules(
    tree: &Tree,
    text: &str,
    at: usize,
    word: &Range<usize>,
    node: Node,
    out: &mut Lookup,
) {
    let php = Php::new(tree, text, node);
    if include_rule(&php, tree, at, out) {
        return;
    }
    if node.kind() == "comment" {
        let run = doc_type_at(text, node.byte_range(), at).and_then(|run| text.get(run));
        if let Some(written) = run {
            set_class(&php, written, out);
        }
        return;
    }
    if this_rule(&php, node, out) || use_rule(&php, node, out) {
        return;
    }
    let before = at.min(word.start);
    node_rules(&php, tree, word, node, before, out);
}

fn node_rules(
    php: &Php,
    tree: &Tree,
    word: &Range<usize>,
    node: Node,
    before: usize,
    out: &mut Lookup,
) {
    let Some(parent) = node.parent() else { return };
    let named = |field: &str| {
        parent
            .child_by_field_name(field)
            .is_some_and(|child| child.byte_range() == node.byte_range())
    };
    let kind = parent.kind();
    let written = written_name(node);
    let class_word =
        (node.kind() == "name" && kind != "variable_name") || node.kind() == "relative_scope";
    let static_prop = parent
        .parent()
        .filter(|grand| grand.kind() == "scoped_property_access_expression")
        .filter(|grand| kind == "variable_name" && last_named(*grand) == Some(parent));
    if kind == "scoped_call_expression" && named("name") {
        out.want = Want::Method;
        scoped(php, parent.child_by_field_name("scope"), out);
    } else if kind == "class_constant_access_expression"
        && last_named(parent) == Some(node)
        && first_named(parent) != Some(node)
    {
        out.want = Want::Const;
        scoped(php, first_named(parent), out);
    } else if let Some(grand) = static_prop {
        out.want = Want::Property;
        scoped(php, first_named(grand), out);
    } else if kind.ends_with("member_call_expression") && named("name") {
        out.want = Want::Method;
        member(php, tree, parent, node, before, out);
    } else if kind.ends_with("member_access_expression") && named("name") {
        out.want = Want::Property;
        member(php, tree, parent, node, before, out);
    } else if class_word
        && (out.want == Want::Class
            || class_position(written, php.text)
            || after(php.text, word.end).starts_with("::"))
    {
        out.want = Want::Class;
        set_class(php, node_text(written, php.text).trim(), out);
    } else if out.want == Want::Callable {
        out.want = Want::Function;
    } else if bare_constant(node, php.text) {
        out.want = Want::Const;
    }
}

/// `include 'a/b.php'` with the cursor in the string: the lookup is for a file.
fn include_rule(php: &Php, tree: &Tree, at: usize, out: &mut Lookup) -> bool {
    let Some(mut node) = tree.root_node().descendant_for_byte_range(at, at) else {
        return false;
    };
    // The string is the cursor's node or one of its first parents.
    for _ in 0..3 {
        if matches!(node.kind(), "string" | "encapsed_string") {
            break;
        }
        let Some(parent) = node.parent() else {
            return false;
        };
        node = parent;
    }
    if !matches!(node.kind(), "string" | "encapsed_string") {
        return false;
    }
    let mut up = node.parent();
    while let Some(this) = up.filter(|this| this.kind() == "parenthesized_expression") {
        up = this.parent();
    }
    if !up.is_some_and(|this| INCLUDES.contains(&this.kind())) {
        return false;
    }
    let raw = node_text(node, php.text).trim_matches(['\'', '"']);
    if raw.is_empty() || raw.contains(['$', '{']) {
        return false;
    }
    out.name = raw.to_string();
    out.want = Want::File;
    true
}

/// `$this` alone leads to the enclosing class.
fn this_rule(php: &Php, node: Node, out: &mut Lookup) -> bool {
    let var = match node.parent() {
        Some(parent) if node.kind() == "name" && parent.kind() == "variable_name" => parent,
        _ => node,
    };
    if var.kind() != "variable_name" || node_text(var, php.text) != "$this" {
        return false;
    }
    let Some(full) = php.self_name() else {
        return false;
    };
    out.name = short_name(&full).to_string();
    out.want = Want::Class;
    out.class = Some(full);
    true
}

/// A name in `use App\Foo;`, `use function App\f;` or a group `use App\{Foo, Bar};`.
fn use_rule(php: &Php, node: Node, out: &mut Lookup) -> bool {
    let Some(clause) = ancestor(node, &["namespace_use_clause"]) else {
        return false;
    };
    let Some(first) = first_named(clause) else {
        return false;
    };
    let target = node_text(first, php.text).trim().trim_start_matches('\\');
    let full = php
        .facts
        .uses
        .iter()
        .map(|(_, full)| full)
        .find(|full| full.as_str() == target || full.ends_with(&format!("\\{target}")))
        .map_or_else(|| target.to_string(), Clone::clone);
    out.name = short_name(&full).to_string();
    match use_type(clause) {
        Some("function") => out.want = Want::Function,
        Some(_) => out.want = Want::Const,
        None => {
            out.want = Want::Class;
            out.class = Some(full);
        }
    }
    true
}

/// `function` or `const` of a `use` declaration; None for a class import.
pub(crate) fn use_type(node: Node) -> Option<&'static str> {
    let mut current = Some(node);
    while let Some(this) = current {
        for kid in kids(this) {
            match kid.kind() {
                "function" => return Some("function"),
                "const" => return Some("const"),
                _ => {}
            }
        }
        if this.kind() == "namespace_use_declaration" {
            break;
        }
        current = this.parent();
    }
    None
}

fn short_name(full: &str) -> &str {
    full.rsplit('\\').next().unwrap_or(full)
}

/// The class of a written name goes to `class` (full name) and `name` (short name). A primitive
/// type has no class: the lookup stays as it was.
fn set_class(php: &Php, written: &str, out: &mut Lookup) {
    let full = if matches!(
        written.to_ascii_lowercase().as_str(),
        "self" | "static" | "parent"
    ) {
        php.class_name(written)
    } else {
        pick_type(written).and_then(|name| php.class_name(&name))
    };
    let Some(full) = full else { return };
    out.name = short_name(&full).to_string();
    out.want = Want::Class;
    out.class = Some(full);
}

/// The whole qualified name that `node` is a part of.
pub(crate) fn written_name(node: Node) -> Node {
    let mut written = node;
    while let Some(parent) = written.parent() {
        if !matches!(
            parent.kind(),
            "qualified_name" | "relative_name" | "namespace_name" | "namespace_name_as_prefix"
        ) {
            break;
        }
        written = parent;
    }
    written
}

/// Whether the written name is in a place that names a class.
pub(crate) fn class_position(written: Node, text: &str) -> bool {
    let Some(parent) = written.parent() else {
        return false;
    };
    let same = |field: &str| {
        parent
            .child_by_field_name(field)
            .is_some_and(|child| child.byte_range() == written.byte_range())
    };
    match parent.kind() {
        "named_type"
        | "base_clause"
        | "class_interface_clause"
        | "type_list"
        | "attribute"
        | "use_declaration"
        | "object_creation_expression" => written.kind() != "arguments",
        "scoped_call_expression" | "scoped_property_access_expression" => same("scope"),
        "class_constant_access_expression" => first_named(parent) == Some(written),
        "binary_expression" => {
            same("right")
                && parent
                    .child_by_field_name("operator")
                    .is_some_and(|op| node_text(op, text) == "instanceof")
        }
        "namespace_use_clause" => use_type(parent).is_none(),
        _ => false,
    }
}

/// A constant written alone (`LIMIT`, `PHP_EOL`).
pub(crate) fn bare_constant(node: Node, text: &str) -> bool {
    if node.kind() != "name" {
        return false;
    }
    let lower = node_text(node, text).to_ascii_lowercase();
    if matches!(lower.as_str(), "true" | "false" | "null") {
        return false;
    }
    let written = written_name(node);
    let Some(parent) = written.parent() else {
        return false;
    };
    let same = |field: &str| {
        parent
            .child_by_field_name(field)
            .is_some_and(|child| child.byte_range() == written.byte_range())
    };
    match parent.kind() {
        "argument" | "enum_case" => !same("name"),
        "assignment_expression" | "augmented_assignment_expression" => same("right"),
        "const_element" => first_named(parent) != Some(written),
        "binary_expression"
        | "return_statement"
        | "array_element_initializer"
        | "parenthesized_expression"
        | "unary_op_expression"
        | "conditional_expression"
        | "echo_statement"
        | "match_condition_list"
        | "match_conditional_expression"
        | "case_statement"
        | "expression_statement"
        | "subscript_expression"
        | "pair"
        | "property_element"
        | "simple_parameter"
        | "property_promotion_parameter"
        | "sequence_expression"
        | "throw_expression"
        | "cast_expression" => true,
        _ => false,
    }
}

/// `Foo::m`, `self::m`, `parent::m`.
fn scoped(php: &Php, scope: Option<Node>, out: &mut Lookup) {
    let Some(scope) = scope else { return };
    let written = node_text(scope, php.text).trim();
    match written.to_ascii_lowercase().as_str() {
        "self" | "static" => out.self_class = php.class_name(written),
        _ => out.class = php.class_name(written),
    }
}

enum Receiver {
    SelfClass(String),
    Class(String),
    Call(Option<String>, String),
    Prop(String, String),
}

/// `$this->m`, `$x->m`, `$this->p->m`, `f()->m`, `Foo::f()->m`, `$this->f()->m`.
fn member(php: &Php, tree: &Tree, access: Node, name: Node, before: usize, out: &mut Lookup) {
    let object = access
        .child_by_field_name("object")
        .or_else(|| first_named(access));
    let Some(object) = object.filter(|object| object.byte_range() != name.byte_range()) else {
        return;
    };
    match receiver(php, tree, object, before) {
        Some(Receiver::SelfClass(class)) => out.self_class = Some(class),
        Some(Receiver::Class(class)) => out.class = Some(class),
        Some(Receiver::Call(class, name)) => out.call = Some((class, name)),
        Some(Receiver::Prop(class, name)) => out.prop = Some((class, name)),
        None => {}
    }
}

fn receiver(php: &Php, tree: &Tree, object: Node, before: usize) -> Option<Receiver> {
    let written = node_text(object, php.text).trim();
    if written == "$this" {
        return php.self_name().map(Receiver::SelfClass);
    }
    let field = |node: Node, name: &str| {
        node.child_by_field_name(name)
            .map(|child| node_text(child, php.text).trim())
    };
    match object.kind() {
        "variable_name" => {
            let scope = ancestor(object, &FUNCTION_KINDS).unwrap_or_else(|| tree.root_node());
            match variable_type(php, scope, written, before)? {
                Typed::Class(class) => Some(Receiver::Class(class)),
                Typed::Call(class, name) => Some(Receiver::Call(class, name)),
            }
        }
        "member_access_expression" | "nullsafe_member_access_expression" => {
            let inner = receiver(php, tree, object.child_by_field_name("object")?, before)?;
            match inner {
                Receiver::SelfClass(class) | Receiver::Class(class) => {
                    Some(Receiver::Prop(class, field(object, "name")?.to_string()))
                }
                _ => None,
            }
        }
        "member_call_expression" | "nullsafe_member_call_expression" => {
            let inner = receiver(php, tree, object.child_by_field_name("object")?, before)?;
            match inner {
                Receiver::SelfClass(class) | Receiver::Class(class) => Some(Receiver::Call(
                    Some(class),
                    field(object, "name")?.to_string(),
                )),
                _ => None,
            }
        }
        "function_call_expression" => {
            let function = field(object, "function")?;
            Some(Receiver::Call(None, short_name(function).to_string()))
        }
        "scoped_call_expression" => {
            let class = php.class_name(field(object, "scope")?);
            Some(Receiver::Call(class, field(object, "name")?.to_string()))
        }
        _ => None,
    }
}

/// The class name in a doc tag type (`@var`, `@param`, `@return`, `@throws`) that holds `at`, as
/// a byte range of the text: the run of name chars and `\` around `at`.
pub(crate) fn doc_type_at(text: &str, comment: Range<usize>, at: usize) -> Option<Range<usize>> {
    if at < comment.start || at > comment.end {
        return None;
    }
    let line_start = text
        .get(..at)?
        .rfind('\n')
        .map_or(0, |i| i + 1)
        .max(comment.start);
    let line_end = text
        .get(at..)?
        .find('\n')
        .map_or(text.len(), |i| at + i)
        .min(comment.end);
    let line = text.get(line_start..line_end)?;
    for tag in DOC_TAGS {
        let Some(found) = line.find(tag) else {
            continue;
        };
        let after_tag = line_start + found + tag.len();
        if !text
            .get(after_tag..line_end)?
            .starts_with(char::is_whitespace)
        {
            continue;
        }
        let token = type_token(text, after_tag, line_end)?;
        if at >= token.start && at <= token.end {
            return name_run(text, &token, at);
        }
    }
    None
}

/// The first word after a tag, or the second when the first is a variable (`@var $x Foo`).
fn type_token(text: &str, from: usize, to: usize) -> Option<Range<usize>> {
    let mut words = Vec::new();
    let mut start = None;
    for (i, c) in text.get(from..to)?.char_indices() {
        match (c.is_whitespace(), start) {
            (false, None) => start = Some(from + i),
            (true, Some(begin)) => {
                words.push(begin..from + i);
                start = None;
            }
            _ => {}
        }
    }
    if let Some(begin) = start {
        words.push(begin..to);
    }
    let first = words.first()?.clone();
    if text.get(first.clone())?.starts_with('$') {
        return words.get(1).cloned();
    }
    Some(first)
}

fn name_run(text: &str, token: &Range<usize>, at: usize) -> Option<Range<usize>> {
    let bytes = text.as_bytes();
    let is_name = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'\\';
    let mut start = at.min(token.end);
    while start > token.start && is_name(bytes[start - 1]) {
        start -= 1;
    }
    let mut end = at.max(token.start);
    while end < token.end && is_name(bytes[end]) {
        end += 1;
    }
    (start < end).then_some(start..end)
}
