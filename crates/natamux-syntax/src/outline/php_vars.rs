//! PHP local variables (T-0443): the scope of a variable, its declaration and its occurrences,
//! read from one tree. The app answers a click on a variable from the buffer with it.

use tree_sitter::{Node, Tree};

use crate::php_facts::{kids, node_text};
use crate::php_types::{FUNCTION_KINDS, first_named, last_named, variable_type_name};

/// One `$x` in the text. Bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VarPlace {
    pub start: usize,
    pub end: usize,
    pub write: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VarAnswer {
    /// With the `$`.
    pub name: String,
    /// The declaration is a parameter.
    pub is_param: bool,
    pub declaration: Option<VarPlace>,
    /// Every occurrence in the scope in source order, the declaration too.
    pub occurrences: Vec<VarPlace>,
    /// Short class name, when known: a parameter type, `@param`, `@var`, `new Foo`.
    pub type_name: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Read,
    Write,
    Param,
}

/// The variable at byte `at`; None when `at` is not on a PHP local variable: `$this`, a static
/// property name (`Foo::$x`) and a property declaration are not.
pub fn variable_at(tree: &Tree, text: &str, at: usize) -> Option<VarAnswer> {
    let leaf = tree.root_node().descendant_for_byte_range(at, at)?;
    let var = if leaf.kind() == "variable_name" {
        leaf
    } else {
        leaf.parent()
            .filter(|parent| parent.kind() == "variable_name")?
    };
    let name = node_text(var, text);
    if name == "$this" || !is_local(var) {
        return None;
    }
    let scope = scope_of(var, name, text);
    let mut found = Vec::new();
    collect(scope, name, text, &mut found);
    let places: Vec<(VarPlace, Role)> = found
        .iter()
        .map(|(node, forced_read)| {
            let role = if *forced_read {
                Role::Read
            } else {
                role_of(*node)
            };
            let place = VarPlace {
                start: node.start_byte(),
                end: node.end_byte(),
                write: role != Role::Read,
            };
            (place, role)
        })
        .collect();
    let param = places.iter().position(|(_, role)| *role == Role::Param);
    let first_write = places.iter().position(|(_, role)| *role == Role::Write);
    let declaration = param.or(first_write).map(|at| places[at].0.clone());
    Some(VarAnswer {
        name: name.to_string(),
        is_param: param.is_some(),
        declaration,
        occurrences: places.into_iter().map(|(place, _)| place).collect(),
        type_name: variable_type_name(tree, text, var, name, var.start_byte()),
    })
}

/// Not a static property name and not a property declaration.
fn is_local(var: Node) -> bool {
    let Some(parent) = var.parent() else {
        return true;
    };
    match parent.kind() {
        "property_element" => false,
        "scoped_property_access_expression" => last_named(parent) != Some(var),
        _ => true,
    }
}

fn is_closure(kind: &str) -> bool {
    matches!(
        kind,
        "anonymous_function" | "anonymous_function_creation_expression"
    )
}

fn has_param(function: Node, name: &str, text: &str) -> bool {
    function
        .child_by_field_name("parameters")
        .is_some_and(|params| {
            kids(params).iter().any(|param| {
                param
                    .child_by_field_name("name")
                    .is_some_and(|var| node_text(var, text) == name)
            })
        })
}

/// The nearest function, method or closure around `var`; else the file. An arrow function is a
/// scope only for its own parameters. The `use` list of a closure belongs to the outer scope.
fn scope_of<'t>(var: Node<'t>, name: &str, text: &str) -> Node<'t> {
    let mut in_use = false;
    let mut current = var;
    while let Some(parent) = current.parent() {
        match parent.kind() {
            "function_definition" | "method_declaration" => return parent,
            kind if is_closure(kind) => {
                if !in_use {
                    return parent;
                }
                in_use = false;
            }
            "arrow_function" if has_param(parent, name, text) => return parent,
            "anonymous_function_use_clause" => in_use = true,
            _ => {}
        }
        current = parent;
    }
    current
}

/// The occurrences of `name` in `scope`, in source order, with whether the place is only a read
/// by force (the `use` list of a closure inside the scope).
fn collect<'t>(scope: Node<'t>, name: &str, text: &str, found: &mut Vec<(Node<'t>, bool)>) {
    for child in kids(scope) {
        let kind = child.kind();
        if kind == "variable_name" {
            if is_local(child) && node_text(child, text) == name {
                found.push((child, false));
            }
        } else if FUNCTION_KINDS.contains(&kind) {
            if is_closure(kind) {
                for clause in kids(child)
                    .into_iter()
                    .filter(|kid| kid.kind() == "anonymous_function_use_clause")
                {
                    let mut inner = Vec::new();
                    collect(clause, name, text, &mut inner);
                    found.extend(inner.into_iter().map(|(node, _)| (node, true)));
                }
            }
        } else if kind == "property_declaration"
            || (kind == "arrow_function" && has_param(child, name, text))
        {
            // Not this scope's variables.
        } else {
            collect(child, name, text, found);
        }
    }
}

/// How the variable is used at `var`: read, written or declared as a parameter.
fn role_of(var: Node) -> Role {
    let mut current = var;
    while let Some(parent) = current.parent() {
        let is = |field: &str| {
            parent
                .child_by_field_name(field)
                .is_some_and(|child| child == current)
        };
        match parent.kind() {
            "simple_parameter" | "property_promotion_parameter" | "variadic_parameter" => {
                return if is("name") { Role::Param } else { Role::Read };
            }
            "assignment_expression"
            | "reference_assignment_expression"
            | "augmented_assignment_expression" => {
                return if is("left") { Role::Write } else { Role::Read };
            }
            "catch_clause" | "static_variable_declaration" => {
                return if is("name") { Role::Write } else { Role::Read };
            }
            "global_declaration" | "anonymous_function_use_clause" => return Role::Write,
            "foreach_statement" => {
                return if in_foreach_target(parent, current) {
                    Role::Write
                } else {
                    Role::Read
                };
            }
            // `$a[$i] = 1` writes `$a`, not `$i`.
            "subscript_expression" if first_named(parent) != Some(current) => return Role::Read,
            "array_element_initializer"
            | "list_literal"
            | "array_creation_expression"
            | "by_ref"
            | "pair"
            | "subscript_expression" => {}
            _ => return Role::Read,
        }
        current = parent;
    }
    Role::Read
}

/// Between `as` and `)` of a `foreach`.
fn in_foreach_target(foreach: Node, node: Node) -> bool {
    let all = kids(foreach);
    let Some(as_end) = all
        .iter()
        .find(|kid| kid.kind() == "as")
        .map(|kid| kid.end_byte())
    else {
        return false;
    };
    let close = all
        .iter()
        .find(|kid| kid.kind() == ")" && kid.start_byte() >= as_end)
        .map_or(usize::MAX, |kid| kid.start_byte());
    node.start_byte() >= as_end && node.end_byte() <= close
}

#[cfg(test)]
#[path = "php_vars_tests.rs"]
mod tests;
