#![allow(clippy::unwrap_used)]

use super::*;

#[test]
fn the_types_map_gives_a_custom_extension_its_language() {
    let types = Types::parse("phpx:PHP, inc:php,bad,:PHP,x:Nothing");
    assert_eq!(lang_of("a/b.phpx", &types).map(|l| l.name), Some("PHP"));
    assert_eq!(lang_of("a/b.INC", &types).map(|l| l.name), Some("PHP"));
    assert!(lang_of("a/b.phpx", &Types::default()).is_none());
    assert_eq!(
        lang_of("a.php", &Types::default()).map(|l| l.name),
        Some("PHP")
    );
}

#[test]
fn languages_that_are_not_indexed_and_generated_names_have_none() {
    let none = Types::default();
    assert!(lang_of("style.css", &none).is_none());
    assert!(lang_of("notes.md", &none).is_none());
    assert!(lang_of("app.min.js", &none).is_none());
    assert!(lang_of("app.bundle.js", &none).is_none());
    assert!(lang_of("app.js", &none).is_some());
}

#[test]
fn big_binary_and_minified_files_give_no_definitions() {
    let dir = natamux_git::test_support::TempDir::new("parse-skip");
    let lang = lang_of("a.js", &Types::default()).unwrap();
    let write = |name: &str, bytes: &[u8]| {
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    };
    let good = parse_file(&write("good.js", b"function load() {}\n"), lang).unwrap();
    assert_eq!(good.defs.len(), 1);
    let big = format!("function f() {{}}\n{}", "// x\n".repeat(300_000));
    assert!(
        parse_file(&write("big.js", big.as_bytes()), lang)
            .unwrap()
            .defs
            .is_empty()
    );
    let binary = write("bin.js", b"function g() {}\0\0");
    assert!(parse_file(&binary, lang).unwrap().defs.is_empty());
    let long = format!("function h() {{}}\nvar a = \"{}\";\n", "x".repeat(6_000));
    assert!(
        parse_file(&write("long.js", long.as_bytes()), lang)
            .unwrap()
            .defs
            .is_empty()
    );
    assert!(parse_file(&dir.path().join("gone.js"), lang).is_none());
}
