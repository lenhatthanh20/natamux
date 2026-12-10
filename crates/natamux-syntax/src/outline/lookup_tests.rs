#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;
use crate::languages::lang_for;

/// The lookup for the word right after the `§` mark in `marked`.
fn look(path: &str, marked: &str) -> Lookup {
    let at = marked.find('§').unwrap();
    let text = marked.replacen('§', "", 1);
    let end = text[at..]
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .map_or(text.len(), |len| at + len);
    let lang = lang_for(path).unwrap();
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&(lang.grammar)()).unwrap();
    let tree = parser.parse(&text, None).unwrap();
    lookup_at(lang, &tree, &text, at, at..end)
}

fn php(code: &str) -> Lookup {
    look("a.php", &format!("<?php\n{code}\n"))
}

#[test]
fn want_text_round_trips() {
    for want in [
        Want::Any,
        Want::Class,
        Want::Function,
        Want::Method,
        Want::Callable,
        Want::Const,
    ] {
        assert_eq!(Want::parse(want.as_str()), want);
    }
}

#[test]
fn this_call_gives_the_enclosing_class() {
    let found = php("namespace App;\nclass B extends A {\n  function run() { $this->§save(); }\n}");
    assert_eq!(found.name, "save");
    assert_eq!(found.want, Want::Method);
    assert_eq!(found.self_class.as_deref(), Some("App\\B"));
    assert_eq!(found.class, None);
}

#[test]
fn typed_parameter() {
    let found = php("function f(Foo $x) { $x->§save(); }");
    assert_eq!(
        (found.class.as_deref(), found.want),
        (Some("Foo"), Want::Method)
    );
    let nullable = php("function f(?Foo $x) { $x->§save(); }");
    assert_eq!(nullable.class.as_deref(), Some("Foo"));
}

#[test]
fn param_and_var_doc_tags() {
    let param = php("/** @param Foo $x */\nfunction f($x) { $x->§save(); }");
    assert_eq!(param.class.as_deref(), Some("Foo"));
    let var = php("function f() {\n  /** @var Foo $y */\n  $y = make();\n  $y->§save();\n}");
    assert_eq!(var.class.as_deref(), Some("Foo"));
    assert_eq!(var.call, None);
}

#[test]
fn last_new_before_the_cursor() {
    let found = php("function f() { $z = new Foo(); $z->§save(); }");
    assert_eq!(found.class.as_deref(), Some("Foo"));
    let later = php("function f() { $z = new Foo(); $z = new Bar(); $z->§save(); }");
    assert_eq!(later.class.as_deref(), Some("Bar"));
}

#[test]
fn call_results_ask_the_daemon() {
    let function = php("function f() { $a = make(); $a->§save(); }");
    assert_eq!(function.call, Some((None, "make".to_string())));
    let scoped = php("function f() { $a = Foo::build(); $a->§save(); }");
    assert_eq!(
        scoped.call,
        Some((Some("Foo".to_string()), "build".to_string()))
    );
    assert_eq!(scoped.class, None);
}

#[test]
fn static_scopes() {
    let named = php("Foo::§create();");
    assert_eq!(
        (named.class.as_deref(), named.want),
        (Some("Foo"), Want::Method)
    );
    let constant = php("Foo::§LIMIT;");
    assert_eq!(
        (constant.class.as_deref(), constant.want),
        (Some("Foo"), Want::Const)
    );
    let own = php("class B extends A {\n  function run() { self::§create(); }\n}");
    assert_eq!((own.self_class.as_deref(), own.class), (Some("B"), None));
    let parent = php("class B extends A {\n  function run() { parent::§save(); }\n}");
    assert_eq!(parent.class.as_deref(), Some("A"));
}

#[test]
fn alias_and_namespace_resolve() {
    let found = php("namespace App;\nuse App\\Model\\Foo as F;\nF::§create();");
    assert_eq!(found.class.as_deref(), Some("App\\Model\\Foo"));
    let local = php("namespace App;\nFoo::§create();");
    assert_eq!(local.class.as_deref(), Some("App\\Foo"));
}

#[test]
fn unknown_receiver_has_no_class() {
    let found = php("function f() { $unknown->§save(); }");
    assert_eq!(
        (found.class, found.self_class, found.call),
        (None, None, None)
    );
    assert_eq!(found.want, Want::Method);
}

#[test]
fn plain_call_wants_a_function() {
    assert_eq!(php("§foo();").want, Want::Function);
}

#[test]
fn class_positions() {
    assert_eq!(php("$a = new §Foo();").want, Want::Class);
    assert_eq!(php("class B extends §A {}").want, Want::Class);
    assert_eq!(php("function f(§Foo $x) {}").want, Want::Class);
    assert_eq!(php("§Foo::create();").want, Want::Class);
}

#[test]
fn other_languages_use_the_generic_rule() {
    let rust = look("a.rs", "fn main() { §load(); }");
    assert_eq!((rust.want, rust.class), (Want::Callable, None));
    assert_eq!(look("a.ts", "const a = new §Foo();").want, Want::Class);
    assert_eq!(look("a.ts", "let a: §Foo;").want, Want::Class);
    assert_eq!(look("a.py", "x = 1 + §y").want, Want::Any);
}
