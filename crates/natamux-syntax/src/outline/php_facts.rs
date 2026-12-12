//! What the PHP index needs besides the names (T-0434): the file's namespace, its imports, the
//! parents of each class, return types and the files it includes. A plain walk of the tree: no
//! query file, so a grammar rename shows up in one place.

use tree_sitter::{Node, Tree};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PhpClass {
    /// Full name, `\`-joined, no leading `\`.
    pub name: String,
    pub extends: Option<String>,
    pub implements: Vec<String>,
    pub traits: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PhpFacts {
    pub namespace: Option<String>,
    /// (alias, full name)
    pub uses: Vec<(String, String)>,
    pub classes: Vec<PhpClass>,
    /// ("Class::method" or "function", full type name), from a type hint or `@return`.
    pub returns: Vec<(String, String)>,
    /// ("Full\\Class::prop", full type name), from a type hint or `@var`; promoted parameters too.
    pub props: Vec<(String, String)>,
    /// Literal `require`/`include` paths as written.
    pub includes: Vec<String>,
}

const PRIMITIVES: [&str; 22] = [
    "null", "int", "integer", "string", "bool", "boolean", "float", "double", "array", "mixed",
    "void", "callable", "iterable", "object", "resource", "false", "true", "never", "numeric",
    "scalar", "number", "parent",
];

pub(crate) fn node_text<'a>(node: Node, text: &'a str) -> &'a str {
    text.get(node.byte_range()).unwrap_or("")
}

pub(crate) fn kids(node: Node) -> Vec<Node> {
    let mut cursor = node.walk();
    node.children(&mut cursor).collect()
}

/// The one class name in a type text (`?Foo`, `Foo|null`, `Foo`). None for a primitive, a union
/// of two classes or anything that is not a plain name: the type is then unknown.
pub(crate) fn pick_type(raw: &str) -> Option<String> {
    let raw = raw.trim_start_matches([':', ' ', '\t', '\n', '\r']);
    if raw.contains('&') {
        return None;
    }
    let mut found: Vec<&str> = raw
        .split('|')
        .map(|part| part.trim().trim_start_matches('?'))
        .filter(|part| !part.is_empty())
        .filter(|part| {
            !PRIMITIVES
                .iter()
                .any(|name| name.eq_ignore_ascii_case(part))
        })
        .collect();
    found.dedup();
    match found.as_slice() {
        [one]
            if one
                .chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == '\\') =>
        {
            Some((*one).to_string())
        }
        _ => None,
    }
}

/// The words after each `tag` (`@param`) in a doc comment, one list per tag.
pub(crate) fn doc_tags<'a>(doc: &'a str, tag: &str) -> Vec<Vec<&'a str>> {
    let mut found = Vec::new();
    for line in doc.lines() {
        let Some(at) = line.find(tag) else { continue };
        let rest = &line[at + tag.len()..];
        if !rest.starts_with(char::is_whitespace) {
            continue;
        }
        found.push(
            rest.split_whitespace()
                .take_while(|word| *word != "*/")
                .collect(),
        );
    }
    found
}

/// The doc comment right before `node`, or "".
pub(crate) fn doc_of<'a>(node: Node, text: &'a str) -> &'a str {
    match node.prev_sibling() {
        Some(prev) if prev.kind() == "comment" => node_text(prev, text),
        _ => "",
    }
}

/// The names of a clause such as `extends A, B`, `implements X` or `use T;`.
fn clause_names(raw: &str) -> Vec<String> {
    let head = raw.split(['{', ';']).next().unwrap_or("").trim();
    let rest = head
        .split_once(char::is_whitespace)
        .map_or("", |(_, rest)| rest);
    rest.split(',')
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .collect()
}

fn join(namespace: Option<&str>, name: &str) -> String {
    match namespace {
        Some(ns) if !ns.is_empty() => format!("{ns}\\{name}"),
        _ => name.to_string(),
    }
}

/// `name` as PHP resolves it in this file: a leading `\` is already full, else the first part
/// goes through the `use` imports, else the namespace is put in front.
pub fn full_name(facts: &PhpFacts, name: &str) -> String {
    if let Some(full) = name.strip_prefix('\\') {
        return full.to_string();
    }
    let (first, rest) = match name.split_once('\\') {
        Some((first, rest)) => (first, Some(rest)),
        None => (name, None),
    };
    let import = facts
        .uses
        .iter()
        .find(|(alias, _)| alias.eq_ignore_ascii_case(first));
    match (import, rest) {
        (Some((_, full)), Some(rest)) => format!("{full}\\{rest}"),
        (Some((_, full)), None) => full.clone(),
        (None, _) => join(facts.namespace.as_deref(), name),
    }
}

/// The imports of one `use` declaration, as (alias, full name). Function and constant imports
/// are left out: they never name a class.
fn parse_use(raw: &str) -> Vec<(String, String)> {
    let body = raw.trim().trim_end_matches(';').trim();
    let body = body.strip_prefix("use").unwrap_or(body).trim();
    let (prefix, list) = match body.split_once('{') {
        Some((prefix, rest)) => (prefix.trim(), rest.trim_end_matches('}')),
        None => ("", body),
    };
    if prefix.starts_with("function ") || prefix.starts_with("const ") {
        return Vec::new();
    }
    let mut found = Vec::new();
    for part in list.split(',') {
        let words: Vec<&str> = part.split_whitespace().collect();
        let (name, alias) = match words.as_slice() {
            [name] => (*name, None),
            [name, as_word, alias] if as_word.eq_ignore_ascii_case("as") => (*name, Some(*alias)),
            _ => continue,
        };
        let full = format!("{prefix}{name}")
            .trim_start_matches('\\')
            .to_string();
        let alias = alias.unwrap_or_else(|| full.rsplit('\\').next().unwrap_or(&full));
        found.push((alias.to_string(), full.clone()));
    }
    found
}

struct Walk<'a> {
    text: &'a str,
    facts: PhpFacts,
    /// The namespace in force at the node being walked.
    ns: Option<String>,
    /// Index into `facts.classes` of the class being walked.
    current: Option<usize>,
}

impl Walk<'_> {
    fn visit(&mut self, node: Node) {
        match node.kind() {
            "namespace_definition" => self.namespace(node),
            "namespace_use_declaration" => {
                let uses = parse_use(node_text(node, self.text));
                self.facts.uses.extend(uses);
            }
            "class_declaration"
            | "interface_declaration"
            | "trait_declaration"
            | "enum_declaration" => self.class(node),
            "use_declaration" => {
                let names = clause_names(node_text(node, self.text));
                if let Some(class) = self.current.and_then(|at| self.facts.classes.get_mut(at)) {
                    class.traits.extend(names);
                }
            }
            "function_definition" | "method_declaration" => {
                self.function(node);
                self.children(node);
            }
            "property_declaration" => self.property(node),
            "property_promotion_parameter" => self.promoted(node),
            "include_expression"
            | "include_once_expression"
            | "require_expression"
            | "require_once_expression" => self.include(node),
            _ => self.children(node),
        }
    }

    fn children(&mut self, node: Node) {
        for child in kids(node) {
            self.visit(child);
        }
    }

    fn namespace(&mut self, node: Node) {
        let name = node.child_by_field_name("name").map(|name| {
            node_text(name, self.text)
                .trim_start_matches('\\')
                .to_string()
        });
        if self.facts.namespace.is_none() {
            self.facts.namespace.clone_from(&name);
        }
        match node.child_by_field_name("body") {
            // The block form: the namespace ends with the block.
            Some(body) => {
                let old = std::mem::replace(&mut self.ns, name);
                self.children(body);
                self.ns = old;
            }
            None => self.ns = name,
        }
    }

    fn class(&mut self, node: Node) {
        let Some(name) = node.child_by_field_name("name") else {
            return self.children(node);
        };
        let mut class = PhpClass {
            name: join(self.ns.as_deref(), node_text(name, self.text)),
            ..PhpClass::default()
        };
        let mut body = Vec::new();
        for child in kids(node) {
            match child.kind() {
                // An interface may extend several: the rest are parents too.
                "base_clause" => {
                    let mut names = clause_names(node_text(child, self.text)).into_iter();
                    class.extends = names.next();
                    class.implements.extend(names);
                }
                "class_interface_clause" => {
                    class
                        .implements
                        .extend(clause_names(node_text(child, self.text)));
                }
                _ => body.push(child),
            }
        }
        let saved = self.current;
        self.facts.classes.push(class);
        self.current = Some(self.facts.classes.len() - 1);
        for child in body {
            self.visit(child);
        }
        self.current = saved;
    }

    fn function(&mut self, node: Node) {
        let Some(name) = node.child_by_field_name("name") else {
            return;
        };
        let name = node_text(name, self.text);
        let owner = self
            .current
            .and_then(|at| self.facts.classes.get(at))
            .map(|class| class.name.clone());
        let raw = node
            .child_by_field_name("return_type")
            .and_then(|kind| pick_type(node_text(kind, self.text)))
            .or_else(|| {
                let doc = doc_of(node, self.text);
                doc_tags(doc, "@return")
                    .first()
                    .and_then(|words| words.first())
                    .and_then(|word| pick_type(word))
            });
        let Some(raw) = raw else { return };
        // `self` and `static` are the class itself; a leading `\` keeps them from resolving.
        let kind = if matches!(raw.as_str(), "self" | "static") {
            match &owner {
                Some(class) => format!("\\{class}"),
                None => return,
            }
        } else {
            raw
        };
        let key = match owner {
            Some(class) => format!("{class}::{name}"),
            None => name.to_string(),
        };
        self.facts.returns.push((key, kind));
    }

    /// `private Repo $repo;` or `/** @var Repo */ private $repo;`: the type goes to every
    /// property of the declaration.
    fn property(&mut self, node: Node) {
        let raw = node
            .child_by_field_name("type")
            .and_then(|kind| pick_type(node_text(kind, self.text)))
            .or_else(|| {
                let doc = doc_of(node, self.text);
                let words = doc_tags(doc, "@var").into_iter().next()?;
                let word = words.into_iter().find(|word| !word.starts_with('$'))?;
                pick_type(word)
            });
        let names: Vec<String> = kids(node)
            .into_iter()
            .filter(|kid| kid.kind() == "property_element")
            .filter_map(|element| {
                let var = kids(element)
                    .into_iter()
                    .find(|kid| kid.kind() == "variable_name")?;
                Some(
                    node_text(var, self.text)
                        .trim_start_matches('$')
                        .to_string(),
                )
            })
            .collect();
        for name in names {
            self.add_prop(&name, raw.clone());
        }
    }

    fn promoted(&mut self, node: Node) {
        let name = node.child_by_field_name("name").map(|var| {
            node_text(var, self.text)
                .trim_start_matches('$')
                .to_string()
        });
        let raw = node
            .child_by_field_name("type")
            .and_then(|kind| pick_type(node_text(kind, self.text)));
        if let Some(name) = name {
            self.add_prop(&name, raw);
        }
    }

    fn add_prop(&mut self, name: &str, raw: Option<String>) {
        let owner = self
            .current
            .and_then(|at| self.facts.classes.get(at))
            .map(|class| class.name.clone());
        let (Some(owner), Some(raw)) = (owner, raw) else {
            return;
        };
        // `self` and `static` are the class itself; a leading `\` keeps them from resolving.
        let kind = if matches!(raw.as_str(), "self" | "static") {
            format!("\\{owner}")
        } else {
            raw
        };
        self.facts.props.push((format!("{owner}::{name}"), kind));
    }

    fn include(&mut self, node: Node) {
        let mut cursor = node.walk();
        let mut arg = node.named_children(&mut cursor).next();
        while let Some(inner) = arg.filter(|arg| arg.kind() == "parenthesized_expression") {
            let mut inner_cursor = inner.walk();
            arg = inner.named_children(&mut inner_cursor).next();
        }
        let Some(arg) = arg.filter(|arg| matches!(arg.kind(), "string" | "encapsed_string")) else {
            return;
        };
        let raw = node_text(arg, self.text).trim_matches(['\'', '"']);
        if !raw.is_empty() && !raw.contains(['$', '{']) {
            self.facts.includes.push(raw.to_string());
        }
    }
}

/// The facts of a PHP file.
pub fn php_facts(tree: &Tree, text: &str) -> PhpFacts {
    let mut walk = Walk {
        text,
        facts: PhpFacts::default(),
        ns: None,
        current: None,
    };
    walk.visit(tree.root_node());
    let mut facts = walk.facts;
    // Imports can come after a class in the text order the walk met; resolve at the end.
    let resolved = facts.clone();
    for class in &mut facts.classes {
        class.extends = class.extends.take().map(|name| full_name(&resolved, &name));
        for name in class.implements.iter_mut().chain(class.traits.iter_mut()) {
            *name = full_name(&resolved, name);
        }
    }
    for (_, kind) in facts.returns.iter_mut().chain(facts.props.iter_mut()) {
        *kind = full_name(&resolved, kind);
    }
    facts
}

#[cfg(test)]
#[path = "php_facts_tests.rs"]
mod tests;
