#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;
use crate::languages::lang_for;

/// The 0-based lines of the usages of `name`.
fn lines(path: &str, text: &str, name: &str, kind: Kind) -> Vec<usize> {
    let lang = lang_for(path).unwrap();
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&(lang.grammar)()).unwrap();
    let tree = parser.parse(text, None).unwrap();
    usages_in(lang, &tree, text, &Target { name, kind })
        .into_iter()
        .map(|range| text[..range.start].matches('\n').count())
        .collect()
}

#[test]
fn identifiers_outside_strings_and_comments() {
    let text = "fn load() {}\nfn main() {\n    load();\n    let s = \"load\";\n    // load\n    let loaded = 1;\n}\n";
    assert_eq!(lines("a.rs", text, "load", Kind::Function), [0, 2]);
}

#[test]
fn typescript_uses_the_identifier_rule() {
    let text = "class A { run() {} }\nnew A().run();\nconst s = 'run';\n";
    assert_eq!(lines("a.ts", text, "run", Kind::Method), [0, 1]);
}

#[test]
fn php_method_calls() {
    let text = "<?php\nclass A { function save() {} }\n$a->save();\n$a?->save();\nA::save();\nsave();\n$x = 'save';\n// save\n$o->save;\n";
    assert_eq!(lines("a.php", text, "save", Kind::Method), [2, 3, 4]);
}

#[test]
fn php_function_calls_ignore_case() {
    let text = "<?php\nfunction helper() {}\nhelper();\nHELPER();\n$o->helper();\nuse function App\\helper;\n";
    assert_eq!(lines("a.php", text, "helper", Kind::Function), [2, 3, 5]);
}

#[test]
fn php_properties() {
    let text =
        "<?php\nclass A {\n  private $p;\n  function f() { return $this->p . self::$p . $p; }\n}\n";
    assert_eq!(lines("a.php", text, "p", Kind::Property), [3, 3]);
}

#[test]
fn php_constants() {
    let text = "<?php\nconst LIMIT = 1;\nclass A { const LIMIT = 2; }\necho A::LIMIT . LIMIT;\n$x = 'LIMIT';\n";
    assert_eq!(lines("a.php", text, "LIMIT", Kind::Const), [3, 3]);
}

#[test]
fn php_class_positions_and_doc_tags() {
    let text = "<?php\nnamespace App;\nuse Lib\\Foo;\nclass B extends Foo {\n    /** @var Foo */\n    private $f;\n    function m(Foo $x): Foo { return new Foo(); }\n}\n$a = Foo::make();\n$c = 'Foo';\n// Foo\n";
    assert_eq!(
        lines("a.php", text, "Foo", Kind::Class),
        [2, 3, 4, 6, 6, 6, 8]
    );
}

#[test]
fn php_class_name_ignores_case() {
    let text = "<?php\n$a = new foo();\n";
    assert_eq!(lines("a.php", text, "Foo", Kind::Class), [1]);
}

#[test]
fn a_part_of_a_word_is_no_match() {
    let text = "fn load() {}\nfn reload() {}\nfn loader() {}\n";
    assert_eq!(lines("a.rs", text, "load", Kind::Function), [0]);
}

#[test]
fn files_have_no_usages() {
    assert!(lines("a.php", "<?php\nrequire 'a.php';\n", "a", Kind::File).is_empty());
}
