#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;
use crate::languages::lang_for;

fn defs(path: &str, text: &str) -> Vec<Definition> {
    let lang = lang_for(path).unwrap();
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&(lang.grammar)()).unwrap();
    let tree = parser.parse(text, None).unwrap();
    definitions(lang, &tree, text)
}

fn find<'a>(all: &'a [Definition], name: &str) -> &'a Definition {
    all.iter().find(|def| def.name == name).unwrap()
}

#[test]
fn kind_text_round_trips() {
    for kind in [
        Kind::Class,
        Kind::Function,
        Kind::Method,
        Kind::Const,
        Kind::Other,
    ] {
        assert_eq!(Kind::parse(kind.as_str()), kind);
    }
    assert_eq!(Kind::parse("nonsense"), Kind::Other);
}

#[test]
fn rust_functions_and_impl() {
    let text = "pub fn load() {}\nstruct Foo;\nimpl Foo {\n    fn save(&self) {}\n}\n";
    let all = defs("a.rs", text);
    let load = find(&all, "load");
    assert_eq!((load.kind, load.row, load.column), (Kind::Function, 0, 7));
    assert_eq!(load.text, "pub fn load");
    assert_eq!(find(&all, "Foo").kind, Kind::Class);
    // The impl itself is no definition; its function is a method of the type.
    assert_eq!(all.iter().filter(|def| def.name == "Foo").count(), 1);
    let save = find(&all, "save");
    assert_eq!(
        (save.kind, save.container.as_deref(), save.row),
        (Kind::Method, Some("Foo"), 3)
    );
}

#[test]
fn php_class_and_method() {
    let text = "<?php\nfunction helper() {}\nclass A {\n    public function save() {}\n}\n";
    let all = defs("a.php", text);
    assert_eq!(find(&all, "helper").kind, Kind::Function);
    assert_eq!(find(&all, "A").kind, Kind::Class);
    let save = find(&all, "save");
    assert_eq!(
        (save.kind, save.container.as_deref(), save.row, save.column),
        (Kind::Method, Some("A"), 3, 20)
    );
}

#[test]
fn typescript_class_method_and_arrow() {
    let text = "class A {\n  run() {}\n}\nconst go = () => 1;\nconst n = 2;\n";
    let all = defs("a.ts", text);
    assert_eq!(find(&all, "run").kind, Kind::Method);
    assert_eq!(find(&all, "run").container.as_deref(), Some("A"));
    assert_eq!(find(&all, "go").kind, Kind::Function);
    assert_eq!(find(&all, "n").kind, Kind::Const);
}

#[test]
fn python_method_and_function() {
    let text = "def top():\n    pass\n\nclass K:\n    def m(self):\n        pass\n";
    let all = defs("a.py", text);
    assert_eq!(find(&all, "top").kind, Kind::Function);
    assert_eq!(find(&all, "K").kind, Kind::Class);
    assert_eq!(find(&all, "m").kind, Kind::Method);
    assert_eq!(find(&all, "m").container.as_deref(), Some("K"));
}

#[test]
fn go_java_c_have_definitions() {
    let go = defs("a.go", "package a\nfunc Load() {}\ntype S struct{}\n");
    assert_eq!(find(&go, "Load").kind, Kind::Function);
    assert_eq!(find(&go, "S").kind, Kind::Class);
    let java = defs("A.java", "class A {\n  void run() {}\n}\n");
    assert_eq!(find(&java, "run").kind, Kind::Method);
    let c = defs("a.c", "int load(void) { return 1; }\n");
    assert!(c.iter().any(|def| def.name == "load"));
}

#[test]
fn columns_count_chars() {
    let all = defs("a.rs", "const ÄÖ: u8 = 1; fn load() {}\n");
    assert_eq!(find(&all, "load").column, 21);
}

// The test needs the CSS and JSON grammars, which only the all-grammars build links.
#[cfg(feature = "all-grammars")]
#[test]
fn languages_without_an_index_give_nothing() {
    assert!(defs("a.css", "a { color: red }\n").is_empty());
    assert!(defs("a.json", "{\"a\": 1}\n").is_empty());
}

#[test]
fn named_definitions_match_the_whole_outline_for_that_name() {
    let text = "class A {\n  run() {}\n}\nfunction load() {}\nconst go = () => load();\n";
    let lang = lang_for("a.ts").unwrap();
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&(lang.grammar)()).unwrap();
    let tree = parser.parse(text, None).unwrap();
    for name in ["run", "load", "go", "A", "missing"] {
        let all = definitions(lang, &tree, text);
        let want: Vec<_> = all.iter().filter(|def| def.name == name).collect();
        let near = definitions_named(lang, &tree, text, name);
        let got: Vec<_> = near.iter().filter(|def| def.name == name).collect();
        assert_eq!(got, want, "{name}");
    }
}

#[cfg(not(feature = "all-grammars"))]
#[test]
fn a_language_that_is_not_linked_gives_no_grammar() {
    assert!(lang_for("a.css").is_none());
    assert!(lang_for("a.json").is_none());
    assert!(lang_for("a.rs").is_some());
}
