//! What the PHP rules know about the file around a node, and the type of a variable (T-0434,
//! split from `lookup.rs` in T-0443). Used by the lookup and by the variable answer.

use tree_sitter::{Node, Tree};

use crate::php_facts::{
    PhpClass, PhpFacts, doc_of, doc_tags, full_name, kids, node_text, php_facts, pick_type,
};

pub(crate) const CLASS_KINDS: [&str; 4] = [
    "class_declaration",
    "interface_declaration",
    "trait_declaration",
    "enum_declaration",
];

pub(crate) const FUNCTION_KINDS: [&str; 4] = [
    "method_declaration",
    "function_definition",
    "anonymous_function",
    "anonymous_function_creation_expression",
];

pub(crate) fn ancestor<'t>(node: Node<'t>, kinds: &[&str]) -> Option<Node<'t>> {
    let mut current = node.parent();
    while let Some(this) = current {
        if kinds.contains(&this.kind()) {
            return Some(this);
        }
        current = this.parent();
    }
    None
}

pub(crate) fn first_named(node: Node) -> Option<Node> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).next()
}

pub(crate) fn last_named(node: Node) -> Option<Node> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).last()
}

/// What the PHP rules know about the file around the cursor.
pub(crate) struct Php<'a> {
    pub facts: PhpFacts,
    pub text: &'a str,
    /// The enclosing class, as `php_facts` has it.
    pub class: Option<PhpClass>,
}

impl<'a> Php<'a> {
    pub fn new(tree: &Tree, text: &'a str, node: Node) -> Php<'a> {
        let mut php = Php {
            facts: php_facts(tree, text),
            text,
            class: None,
        };
        php.class = php.class_of(node);
        php
    }

    fn class_of(&self, node: Node) -> Option<PhpClass> {
        let name = ancestor(node, &CLASS_KINDS)?.child_by_field_name("name")?;
        let short = node_text(name, self.text);
        let found = self
            .facts
            .classes
            .iter()
            .find(|class| class.name.rsplit('\\').next() == Some(short));
        found.cloned()
    }

    /// The full name of the enclosing class.
    pub fn self_name(&self) -> Option<String> {
        self.class.as_ref().map(|class| class.name.clone())
    }

    /// A class name written in the code, as a full name. `self` and `static` are the enclosing
    /// class, `parent` its parent; None for what has no class.
    pub fn class_name(&self, written: &str) -> Option<String> {
        match written.to_ascii_lowercase().as_str() {
            "self" | "static" => self.self_name(),
            "parent" => self.class.as_ref().and_then(|class| class.extends.clone()),
            _ if written.starts_with('$') => None,
            _ => Some(full_name(&self.facts, written)),
        }
    }

    /// The class in a type text (a hint or a doc tag).
    pub fn type_class(&self, raw: &str) -> Option<String> {
        self.class_name(&pick_type(raw)?)
    }
}

pub(crate) enum Typed {
    Class(String),
    Call(Option<String>, String),
}

/// The type of `$var` inside `scope` (the enclosing function, else the file), by the sources of
/// the spec in order: a typed parameter, `@param`, `@var`, the last assignment before `before`.
pub(crate) fn variable_type(php: &Php, scope: Node, var: &str, before: usize) -> Option<Typed> {
    if FUNCTION_KINDS.contains(&scope.kind())
        && let Some(class) = parameter_type(php, scope, var)
    {
        return Some(Typed::Class(class));
    }
    let mut found = Vec::new();
    collect(scope, before, &mut found);
    let doc_class = found
        .iter()
        .rev()
        .filter(|node| node.kind() == "comment")
        .find_map(|node| var_tag(php, node_text(*node, php.text), var));
    if let Some(class) = doc_class {
        return Some(Typed::Class(class));
    }
    found
        .iter()
        .rev()
        .filter(|node| node.kind() == "assignment_expression" && node.end_byte() <= before)
        .find(|node| assigned_var(php, **node) == Some(var))
        .and_then(|node| assigned_type(php, *node))
}

/// The short class name of `var` for a variable at `node`: the type before `before`, else the
/// last one in the scope (so a declaration answers with the type it gives).
pub(crate) fn variable_type_name(
    tree: &Tree,
    text: &str,
    node: Node,
    var: &str,
    before: usize,
) -> Option<String> {
    let php = Php::new(tree, text, node);
    let scope = ancestor(node, &FUNCTION_KINDS).unwrap_or_else(|| tree.root_node());
    let typed = variable_type(&php, scope, var, before)
        .or_else(|| variable_type(&php, scope, var, text.len()));
    match typed {
        Some(Typed::Class(full)) => full.rsplit('\\').next().map(str::to_string),
        _ => None,
    }
}

/// Comments and assignments that start before `upto`, in source order.
fn collect<'t>(node: Node<'t>, upto: usize, found: &mut Vec<Node<'t>>) {
    if node.start_byte() >= upto {
        return;
    }
    if matches!(node.kind(), "comment" | "assignment_expression") {
        found.push(node);
    }
    for child in kids(node) {
        collect(child, upto, found);
    }
}

fn parameter_type(php: &Php, function: Node, var: &str) -> Option<String> {
    let params = function.child_by_field_name("parameters")?;
    for param in kids(params) {
        let named = param
            .child_by_field_name("name")
            .is_some_and(|name| node_text(name, php.text) == var);
        if !named {
            continue;
        }
        if let Some(raw) = param.child_by_field_name("type") {
            return php.type_class(node_text(raw, php.text));
        }
    }
    let doc = doc_of(function, php.text);
    doc_tags(doc, "@param")
        .iter()
        .find(|words| words.get(1) == Some(&var))
        .and_then(|words| php.type_class(words.first()?))
}

/// `@var Foo $x` or `@var $x Foo`.
fn var_tag(php: &Php, doc: &str, var: &str) -> Option<String> {
    doc_tags(doc, "@var")
        .iter()
        .find_map(|words| match words.as_slice() {
            [raw, name, ..] if *name == var => php.type_class(raw),
            [name, raw, ..] if *name == var => php.type_class(raw),
            _ => None,
        })
}

fn assigned_var<'a>(php: &Php<'a>, assign: Node) -> Option<&'a str> {
    let left = assign.child_by_field_name("left")?;
    Some(node_text(left, php.text))
}

/// `new Foo(...)`, `foo()` or `Foo::bar()`; None for anything else.
fn assigned_type(php: &Php, assign: Node) -> Option<Typed> {
    let right = assign.child_by_field_name("right")?;
    match right.kind() {
        "object_creation_expression" => {
            let class = kids(right)
                .into_iter()
                .find(|kid| matches!(kid.kind(), "name" | "qualified_name" | "relative_name"))?;
            php.class_name(node_text(class, php.text)).map(Typed::Class)
        }
        "function_call_expression" => {
            let function = node_text(right.child_by_field_name("function")?, php.text);
            let short = function.rsplit('\\').next().unwrap_or(function);
            Some(Typed::Call(None, short.to_string()))
        }
        "scoped_call_expression" => {
            let scope = node_text(right.child_by_field_name("scope")?, php.text).trim();
            let name = node_text(right.child_by_field_name("name")?, php.text);
            Some(Typed::Call(php.class_name(scope), name.to_string()))
        }
        _ => None,
    }
}
