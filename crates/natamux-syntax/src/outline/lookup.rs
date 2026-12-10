//! What the syntax at the cursor says about the name to look up (T-0434): a call, a class, and
//! for PHP the class a method belongs to. Pure: the app runs it on the buffer's tree, the daemon
//! then finds the definition with the answer.

use std::ops::Range;

use tree_sitter::{Node, Tree};

use crate::languages::Lang;
use crate::php_facts::{
    PhpClass, PhpFacts, doc_of, doc_tags, full_name, kids, node_text, php_facts, pick_type,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    Any,
    Class,
    Function,
    Method,
    /// A call whose receiver is unknown: a function or a method.
    Callable,
    Const,
}

impl Want {
    pub fn as_str(self) -> &'static str {
        match self {
            Want::Any => "any",
            Want::Class => "class",
            Want::Function => "function",
            Want::Method => "method",
            Want::Callable => "callable",
            Want::Const => "const",
        }
    }

    pub fn parse(text: &str) -> Want {
        match text {
            "class" => Want::Class,
            "function" => Want::Function,
            "method" => Want::Method,
            "callable" => Want::Callable,
            "const" => Want::Const,
            _ => Want::Any,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lookup {
    pub name: String,
    pub want: Want,
    /// Full name, when the syntax names the class (`Foo::`, a typed `$x`, `new Foo`, `@var`).
    pub class: Option<String>,
    /// Full name of the enclosing class, for `$this->`, `self::` and `static::`.
    pub self_class: Option<String>,
    /// `$x = Foo::bar()` gives (Some("Foo"), "bar"); `$x = foo()` gives (None, "foo"): the
    /// daemon finds the declared return type.
    pub call: Option<(Option<String>, String)>,
}

/// The lookup for the word at `word` (the cursor is at `at`, inside it).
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
    };
    let node = tree
        .root_node()
        .descendant_for_byte_range(word.start, word.end);
    lookup.want = generic_want(text, &word, node);
    if let (true, Some(node)) = (lang.name == "PHP", node) {
        php_rules(tree, text, at.min(word.start), &word, node, &mut lookup);
    }
    lookup
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// The word before `start`, past a `\`-joined prefix (`new \App\` gives `new`).
fn prev_word(text: &str, start: usize) -> &str {
    let bytes = text.as_bytes();
    let mut i = start.min(bytes.len());
    while i > 0 && bytes[i - 1] == b'\\' {
        i -= 1;
        while i > 0 && is_word(bytes[i - 1]) {
            i -= 1;
        }
    }
    while i > 0 && bytes[i - 1].is_ascii_whitespace() {
        i -= 1;
    }
    let end = i;
    while i > 0 && is_word(bytes[i - 1]) {
        i -= 1;
    }
    text.get(i..end).unwrap_or("")
}

/// The text after `end`, without the spaces in front.
fn after(text: &str, end: usize) -> &str {
    text.get(end..).unwrap_or("").trim_start()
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

const CLASS_KINDS: [&str; 4] = [
    "class_declaration",
    "interface_declaration",
    "trait_declaration",
    "enum_declaration",
];

const FUNCTION_KINDS: [&str; 4] = [
    "method_declaration",
    "function_definition",
    "anonymous_function",
    "anonymous_function_creation_expression",
];

fn ancestor<'t>(node: Node<'t>, kinds: &[&str]) -> Option<Node<'t>> {
    let mut current = node.parent();
    while let Some(this) = current {
        if kinds.contains(&this.kind()) {
            return Some(this);
        }
        current = this.parent();
    }
    None
}

/// What the PHP rules know about the file around the cursor.
struct Php<'a> {
    facts: PhpFacts,
    text: &'a str,
    /// The enclosing class, as `php_facts` has it.
    class: Option<PhpClass>,
}

impl Php<'_> {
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

    /// A class name written in the code, as a full name. `self` and `static` are the enclosing
    /// class, `parent` its parent; None for what has no class.
    fn class_name(&self, written: &str) -> Option<String> {
        match written.to_ascii_lowercase().as_str() {
            "self" | "static" => self.class.as_ref().map(|class| class.name.clone()),
            "parent" => self.class.as_ref().and_then(|class| class.extends.clone()),
            _ if written.starts_with('$') => None,
            _ => Some(full_name(&self.facts, written)),
        }
    }

    /// The class in a type text (a hint or a doc tag).
    fn type_class(&self, raw: &str) -> Option<String> {
        self.class_name(&pick_type(raw)?)
    }
}

fn php_rules(
    tree: &Tree,
    text: &str,
    before: usize,
    word: &Range<usize>,
    node: Node,
    out: &mut Lookup,
) {
    let facts = php_facts(tree, text);
    let mut php = Php {
        facts,
        text,
        class: None,
    };
    php.class = php.class_of(node);
    let Some(parent) = node.parent() else { return };
    let named = |field: &str| {
        parent
            .child_by_field_name(field)
            .is_some_and(|child| child.byte_range() == node.byte_range())
    };
    let kind = parent.kind();
    if kind == "scoped_call_expression" && named("name") {
        out.want = Want::Method;
        scoped(&php, parent.child_by_field_name("scope"), out);
    } else if kind == "class_constant_access_expression" && last_named(parent) == Some(node) {
        out.want = Want::Const;
        scoped(&php, first_named(parent), out);
    } else if kind.ends_with("member_call_expression") && named("name") {
        out.want = Want::Method;
        member(&php, tree, parent, node, before, out);
    } else if kind.ends_with("member_access_expression") && named("name") {
        out.want = Want::Any;
        member(&php, tree, parent, node, before, out);
    } else if after(text, word.end).starts_with("::") {
        out.want = Want::Class;
    } else if out.want == Want::Callable {
        out.want = Want::Function;
    }
}

fn first_named(node: Node) -> Option<Node> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).next()
}

fn last_named(node: Node) -> Option<Node> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).last()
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

/// `$this->m`, `$x->m`.
fn member(php: &Php, tree: &Tree, access: Node, name: Node, before: usize, out: &mut Lookup) {
    let object = access
        .child_by_field_name("object")
        .or_else(|| first_named(access));
    let Some(object) = object.filter(|object| object.byte_range() != name.byte_range()) else {
        return;
    };
    let written = node_text(object, php.text).trim();
    if written == "$this" {
        out.self_class = php.class.as_ref().map(|class| class.name.clone());
    } else if object.kind() == "variable_name" {
        let scope = ancestor(access, &FUNCTION_KINDS).unwrap_or_else(|| tree.root_node());
        match variable_type(php, scope, written, before) {
            Some(Typed::Class(class)) => out.class = Some(class),
            Some(Typed::Call(class, name)) => out.call = Some((class, name)),
            None => {}
        }
    }
}

enum Typed {
    Class(String),
    Call(Option<String>, String),
}

/// The type of `$var` inside `scope` (the enclosing function, else the file), by the sources of
/// the spec in order: a typed parameter, `@param`, `@var`, the last assignment before `before`.
fn variable_type(php: &Php, scope: Node, var: &str, before: usize) -> Option<Typed> {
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

#[cfg(test)]
#[path = "lookup_tests.rs"]
mod tests;
