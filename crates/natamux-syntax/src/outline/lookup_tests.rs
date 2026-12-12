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
        Want::Property,
        Want::File,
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

#[test]
fn property_access() {
    let own = php("class B { function r() { return $this->§repo; } }");
    assert_eq!(
        (own.want, own.self_class.as_deref()),
        (Want::Property, Some("B"))
    );
    let typed = php("function f(Foo $x) { return $x->§prop; }");
    assert_eq!(
        (typed.want, typed.class.as_deref()),
        (Want::Property, Some("Foo"))
    );
    let null_safe = php("function f(Foo $x) { return $x?->§prop; }");
    assert_eq!(null_safe.want, Want::Property);
    let statics = php("Foo::$§bar;");
    assert_eq!(
        (
            statics.name.as_str(),
            statics.want,
            statics.class.as_deref()
        ),
        ("bar", Want::Property, Some("Foo"))
    );
    let own_static = php("class B { function r() { return self::$§bar; } }");
    assert_eq!(own_static.self_class.as_deref(), Some("B"));
}

#[test]
fn bare_constants() {
    assert_eq!(php("$a = §LIMIT;").want, Want::Const);
    assert_eq!(php("foo(§LIMIT);").want, Want::Const);
    assert_eq!(php("$a = §true;").want, Want::Any);
    assert_eq!(php("const A = 1;\nconst §B = A;").want, Want::Any);
}

#[test]
fn class_names_are_full_names() {
    let imported = php("namespace App;\nuse Lib\\Foo;\n$a = new §Foo();");
    assert_eq!(
        (
            imported.name.as_str(),
            imported.want,
            imported.class.as_deref()
        ),
        ("Foo", Want::Class, Some("Lib\\Foo"))
    );
    let local = php("namespace App;\n$a = new §Foo();");
    assert_eq!(local.class.as_deref(), Some("App\\Foo"));
    let hint = php("namespace App;\nfunction f(§Foo $x) {}");
    assert_eq!(hint.class.as_deref(), Some("App\\Foo"));
    let qualified = php("$a = new \\App\\§Foo();");
    assert_eq!(qualified.class.as_deref(), Some("App\\Foo"));
    let scoped = php("namespace App;\n§Foo::create();");
    assert_eq!(
        (scoped.want, scoped.class.as_deref()),
        (Want::Class, Some("App\\Foo"))
    );
    let class_const = php("namespace App;\n§Foo::class;");
    assert_eq!(class_const.class.as_deref(), Some("App\\Foo"));
    let test = php("namespace App;\n$a instanceof §Foo;");
    assert_eq!(test.class.as_deref(), Some("App\\Foo"));
    let caught = php("namespace App;\ntry {} catch (§Foo $e) {}");
    assert_eq!(caught.class.as_deref(), Some("App\\Foo"));
}

#[test]
fn use_statement_names() {
    let class = php("use App\\§Foo;");
    assert_eq!(
        (class.name.as_str(), class.want, class.class.as_deref()),
        ("Foo", Want::Class, Some("App\\Foo"))
    );
    let group = php("use App\\{§Foo, Bar};");
    assert_eq!(group.class.as_deref(), Some("App\\Foo"));
    let function = php("use function App\\§helper;");
    assert_eq!((function.want, function.class), (Want::Function, None));
}

#[test]
fn doc_tag_types() {
    let var = php("namespace App;\nuse Lib\\Foo;\n/** @var §Foo $x */\n$x = 1;");
    assert_eq!(
        (var.want, var.class.as_deref()),
        (Want::Class, Some("Lib\\Foo"))
    );
    let union = php("namespace App;\n/** @param Foo|§Bar $x */\nfunction f($x) {}");
    assert_eq!(union.class.as_deref(), Some("App\\Bar"));
    let swapped = php("namespace App;\n/** @var $x §Foo */\n$x = 1;");
    assert_eq!(swapped.class.as_deref(), Some("App\\Foo"));
    let thrown = php("namespace App;\n/**\n * @throws §Oops\n */\nfunction f() {}");
    assert_eq!(thrown.class.as_deref(), Some("App\\Oops"));
    let primitive = php("/** @return §int */\nfunction f() {}");
    assert_eq!(primitive.class, None);
    let prose = php("/** Returns §Foo for you. */\nfunction f() {}");
    assert_eq!(prose.class, None);
}

#[test]
fn this_alone_is_the_enclosing_class() {
    let found = php("namespace App;\nclass B { function r() { return $§this; } }");
    assert_eq!(
        (found.name.as_str(), found.want, found.class.as_deref()),
        ("B", Want::Class, Some("App\\B"))
    );
}

#[test]
fn include_strings_are_files() {
    let plain = php("require_once 'lib/§util.php';");
    assert_eq!(
        (plain.name.as_str(), plain.want),
        ("lib/util.php", Want::File)
    );
    let call = php("include(\"a/§b.php\");");
    assert_eq!((call.name.as_str(), call.want), ("a/b.php", Want::File));
    let joined = php("require __DIR__ . '/§d.php';");
    assert_ne!(joined.want, Want::File);
    let other = php("$x = 'lib/§util.php';");
    assert_ne!(other.want, Want::File);
}

#[test]
fn receivers_that_are_properties_or_calls() {
    let prop = php("class B { function r() { $this->repo->§find(); } }");
    assert_eq!(
        (prop.want, prop.prop),
        (Want::Method, Some(("B".to_string(), "repo".to_string())))
    );
    let member = php("class B { function r() { return $this->repo->§size; } }");
    assert_eq!(
        (member.want, member.prop),
        (Want::Property, Some(("B".to_string(), "repo".to_string())))
    );
    let method = php("class B { function r() { $this->make()->§run(); } }");
    assert_eq!(
        method.call,
        Some((Some("B".to_string()), "make".to_string()))
    );
    let scoped = php("namespace App;\nFoo::make()->§run();");
    assert_eq!(
        scoped.call,
        Some((Some("App\\Foo".to_string()), "make".to_string()))
    );
    let function = php("make()->§run();");
    assert_eq!(function.call, Some((None, "make".to_string())));
    let typed = php("function f(Foo $x) { $x->repo->§find(); }");
    assert_eq!(typed.prop, Some(("Foo".to_string(), "repo".to_string())));
}
