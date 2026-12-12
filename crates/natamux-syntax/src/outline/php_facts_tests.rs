#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;
use crate::languages::lang_for;

fn facts(text: &str) -> PhpFacts {
    let lang = lang_for("a.php").unwrap();
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&(lang.grammar)()).unwrap();
    let tree = parser.parse(text, None).unwrap();
    php_facts(&tree, text)
}

#[test]
fn namespace_and_imports() {
    let f = facts(
        "<?php\nnamespace App\\Http;\nuse App\\Model\\Foo as F;\nuse App\\Util\\{Bar, Baz as Z};\nuse Plain;\nuse function App\\helper;\n",
    );
    assert_eq!(f.namespace.as_deref(), Some("App\\Http"));
    let uses: Vec<(&str, &str)> = f
        .uses
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    assert_eq!(
        uses,
        [
            ("F", "App\\Model\\Foo"),
            ("Bar", "App\\Util\\Bar"),
            ("Z", "App\\Util\\Baz"),
            ("Plain", "Plain"),
        ]
    );
}

#[test]
fn block_namespace() {
    let f = facts("<?php\nnamespace A {\n  class X {}\n}\nnamespace B {\n  class Y {}\n}\n");
    let names: Vec<&str> = f.classes.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["A\\X", "B\\Y"]);
    assert_eq!(f.namespace.as_deref(), Some("A"));
}

#[test]
fn class_parents_and_traits() {
    let f = facts(
        "<?php\nnamespace App;\nuse Lib\\Base;\nclass B extends Base implements \\Api\\One, Two {\n  use Loud, \\Lib\\Quiet;\n}\ninterface I extends J, K {}\n",
    );
    let b = &f.classes[0];
    assert_eq!(b.name, "App\\B");
    assert_eq!(b.extends.as_deref(), Some("Lib\\Base"));
    assert_eq!(b.implements, ["Api\\One", "App\\Two"]);
    assert_eq!(b.traits, ["App\\Loud", "Lib\\Quiet"]);
    let i = &f.classes[1];
    assert_eq!(
        (i.extends.as_deref(), i.implements.len()),
        (Some("App\\J"), 1)
    );
}

#[test]
fn return_types_from_hints_and_docs() {
    let f = facts(
        "<?php\nnamespace App;\nclass A {\n  public function make(): ?Foo {}\n  /** @return Bar|null */\n  public function doc() {}\n  public function me(): static {}\n  public function n(): int {}\n}\nfunction free(): Baz {}\n",
    );
    let returns: Vec<(&str, &str)> = f
        .returns
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    assert_eq!(
        returns,
        [
            ("App\\A::make", "App\\Foo"),
            ("App\\A::doc", "App\\Bar"),
            ("App\\A::me", "App\\A"),
            ("free", "App\\Baz"),
        ]
    );
}

#[test]
fn includes_keep_literal_paths_only() {
    let f = facts(
        "<?php\nrequire_once 'a.php';\ninclude(\"b/c.php\");\nrequire __DIR__ . '/d.php';\nfunction f() { require $x; include_once 'e.php'; }\n",
    );
    assert_eq!(f.includes, ["a.php", "b/c.php", "e.php"]);
}

#[test]
fn full_name_rules() {
    let f = PhpFacts {
        namespace: Some("App".into()),
        uses: vec![("F".into(), "Lib\\Foo".into())],
        ..PhpFacts::default()
    };
    assert_eq!(full_name(&f, "F"), "Lib\\Foo");
    assert_eq!(full_name(&f, "f\\Sub"), "Lib\\Foo\\Sub");
    assert_eq!(full_name(&f, "\\Top"), "Top");
    assert_eq!(full_name(&f, "Local"), "App\\Local");
    assert_eq!(full_name(&PhpFacts::default(), "Local"), "Local");
}

#[test]
fn property_types_from_hints_docs_and_promotion() {
    let f = facts(
        "<?php\nnamespace App;\nuse Lib\\Repo;\nclass A {\n  private Repo $repo;\n  /** @var Cache|null */\n  protected $cache;\n  private int $n = 1;\n  public function __construct(private ?Logger $log, string $s, private $untyped) {}\n  public self $me;\n}\n",
    );
    let props: Vec<(&str, &str)> = f
        .props
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    assert_eq!(
        props,
        [
            ("App\\A::repo", "Lib\\Repo"),
            ("App\\A::cache", "App\\Cache"),
            ("App\\A::log", "App\\Logger"),
            ("App\\A::me", "App\\A"),
        ]
    );
}
