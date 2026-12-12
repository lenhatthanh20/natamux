#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::sync::Arc;

use natamux_git::test_support::{run_git, test_repo};

use super::*;
use crate::shared::jobs::{Jobs, system_clock};
use crate::workspaces::symbols::queue::RepoIndex;
use crate::workspaces::symbols::worktree::WorktreeIndex;

fn write(dir: &Path, path: &str, text: &str) {
    let file = dir.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

/// The files are committed and indexed, as the daemon has them when a request comes.
fn built(dir: &Path) -> Arc<WorktreeIndex> {
    run_git(dir, &["add", "--all"]);
    run_git(dir, &["commit", "-m", "work"]);
    let repo = RepoIndex::new("demo", None);
    let worktree = WorktreeIndex::new(dir.to_path_buf(), &repo);
    let jobs = Arc::new(Jobs::new(None, system_clock()));
    worktree.ensure_fresh(&jobs, Some("")).unwrap();
    worktree
}

fn lines(rows: &[&str]) -> String {
    format!("{}\n", rows.join("\n"))
}

fn ask(name: &str, kind: &str, place: (&str, u32, u32)) -> UsageQuery {
    UsageQuery {
        name: name.into(),
        kind: kind.into(),
        path: place.0.into(),
        row: place.1,
        column: place.2,
        ..UsageQuery::default()
    }
}

fn run(dir: &Path, worktree: &WorktreeIndex, query: &UsageQuery) -> UsageList {
    usages(dir, &worktree.snapshot(), query, USAGE_TIME, &|| false).unwrap()
}

fn places(list: &UsageList) -> Vec<(&str, u32)> {
    list.usages
        .iter()
        .map(|usage| (usage.path.as_str(), usage.row))
        .collect()
}

#[test]
fn a_whole_word_is_found_between_other_chars_only() {
    assert!(has_word("a load();", "load", false));
    assert!(has_word("load", "load", false));
    assert!(!has_word("loader(); preload();", "load", false));
    assert!(!has_word("Load();", "load", false));
    assert!(has_word("new FOO();", "foo", true));
    assert!(!has_word("food", "foo", true));
}

#[test]
fn usages_come_by_path_without_the_declaration_strings_and_comments() {
    let (_root, dir) = test_repo();
    write(&dir, "src/a.rs", "fn load() {}\n");
    write(
        &dir,
        "src/b.rs",
        "fn run() {\n    load();\n    // load\n    let s = \"load\";\n}\n",
    );
    write(&dir, "src/c.rs", "fn z() {\n        load();\n}\n");
    write(&dir, "notes.txt", "load load\n");
    let worktree = built(&dir);
    let query = ask("load", "function", ("src/a.rs", 0, 3));
    let list = run(&dir, &worktree, &query);
    assert_eq!(places(&list), [("src/b.rs", 1), ("src/c.rs", 1)]);
    assert_eq!(list.next, None);
    assert_eq!(list.truncated, None);
    let first = &list.usages[0];
    assert_eq!((first.column, first.line_text.as_str()), (4, "load();"));
    assert_eq!(first.range, (0, 4));
    // The line text has no leading white space, the column still counts it.
    assert_eq!(list.usages[1].column, 8);
    assert_eq!(list.usages[1].range, (0, 4));
}

#[test]
fn a_language_without_php_rules_gives_its_identifier_matches() {
    let (_root, dir) = test_repo();
    write(&dir, "x.ts", "export function load() {}\n");
    write(
        &dir,
        "y.ts",
        "const a = load();\n// load\nconst s = \"load\";\n",
    );
    let worktree = built(&dir);
    let list = run(&dir, &worktree, &ask("load", "function", ("x.ts", 0, 16)));
    assert_eq!(places(&list), [("y.ts", 0)]);
}

#[test]
fn a_php_method_is_not_a_usage_on_a_receiver_of_another_class() {
    let (_root, dir) = test_repo();
    write(
        &dir,
        "a.php",
        "<?php\nclass A {\n    public function save() {}\n}\n",
    );
    write(
        &dir,
        "b.php",
        "<?php\nclass B {\n    public function save() {}\n}\n",
    );
    let user = lines(&[
        "<?php",
        "class C extends A {",
        "    public function go(B $b, $x) {",
        "        $b->save();",
        "        $x->save();",
        "        $this->save();",
        "    }",
        "}",
    ]);
    write(&dir, "c.php", &user);
    let worktree = built(&dir);
    let mut query = ask("save", "method", ("a.php", 2, 20));
    query.class = Some("A".into());
    let list = run(&dir, &worktree, &query);
    // `$b->save()` is B's; an untyped receiver and `$this` count.
    assert_eq!(places(&list), [("c.php", 4), ("c.php", 5)]);
}

#[test]
fn a_php_class_is_used_by_its_full_name_only() {
    let (_root, dir) = test_repo();
    write(
        &dir,
        "src/Foo.php",
        "<?php\nnamespace App;\nclass Foo {\n    public static function bar() {}\n}\n",
    );
    write(
        &dir,
        "src/Other.php",
        "<?php\nnamespace Other;\nclass Foo {}\n",
    );
    let user = lines(&[
        "<?php",
        "namespace App\\Http;",
        "use App\\Foo;",
        "class U {",
        "    /** @param Foo $x */",
        "    public function go(Foo $x) {",
        "        $a = new Foo();",
        "        Foo::bar();",
        "    }",
        "}",
    ]);
    write(&dir, "src/use.php", &user);
    let other = lines(&[
        "<?php",
        "namespace Z;",
        "use Other\\Foo;",
        "class V {",
        "    public function go() {",
        "        return new Foo();",
        "    }",
        "}",
    ]);
    write(&dir, "src/other_use.php", &other);
    let worktree = built(&dir);
    let mut query = ask("Foo", "class", ("src/Foo.php", 2, 6));
    query.class = Some("App\\Foo".into());
    let list = run(&dir, &worktree, &query);
    let rows: Vec<u32> = list.usages.iter().map(|usage| usage.row).collect();
    assert!(list.usages.iter().all(|usage| usage.path == "src/use.php"));
    assert_eq!(rows, [2, 4, 5, 6, 7]);
}

#[test]
fn a_php_class_is_found_in_any_letter_case() {
    let (_root, dir) = test_repo();
    write(&dir, "a.php", "<?php\nclass Foo {}\n");
    write(&dir, "b.php", "<?php\n$a = new FOO();\n");
    let worktree = built(&dir);
    let list = run(&dir, &worktree, &ask("Foo", "class", ("a.php", 1, 6)));
    assert_eq!(places(&list), [("b.php", 1)]);
}

#[test]
fn pages_end_after_the_file_that_reaches_100() {
    let (_root, dir) = test_repo();
    write(&dir, "a_decl.rs", "fn target() {}\n");
    for n in 0..25 {
        let mut text = format!("fn f{n:02}() {{\n");
        text.push_str(&"    target();\n".repeat(10));
        text.push_str("}\n");
        write(&dir, &format!("f{n:02}.rs"), &text);
    }
    let worktree = built(&dir);
    let mut query = ask("target", "function", ("a_decl.rs", 0, 3));
    let first = run(&dir, &worktree, &query);
    assert_eq!(first.usages.len(), 100);
    assert_eq!(first.next.as_deref(), Some("f09.rs"));
    query.after = "f09.rs".into();
    let second = run(&dir, &worktree, &query);
    assert_eq!(second.usages.len(), 100);
    assert_eq!(second.usages[0].path, "f10.rs");
    assert_eq!(second.next.as_deref(), Some("f19.rs"));
    query.after = "f19.rs".into();
    let last = run(&dir, &worktree, &query);
    assert_eq!(last.usages.len(), 50);
    assert_eq!(last.next, None);
}

#[test]
fn a_search_that_runs_out_of_time_answers_what_it_has() {
    let (_root, dir) = test_repo();
    write(&dir, "a.rs", "fn target() {}\n");
    write(&dir, "b.rs", "fn b() { target(); }\n");
    let worktree = built(&dir);
    let query = ask("target", "function", ("a.rs", 0, 3));
    let snapshot = worktree.snapshot();
    let none = usages(&dir, &snapshot, &query, Duration::ZERO, &|| false).unwrap();
    assert_eq!(none.truncated.as_deref(), Some("time"));
    assert!(none.usages.is_empty() && none.next.is_none());
}

#[test]
fn a_newer_request_stops_the_older_one() {
    let (_root, dir) = test_repo();
    write(&dir, "a.rs", "fn target() {}\n");
    write(&dir, "b.rs", "fn b() { target(); }\n");
    let worktree = built(&dir);
    let query = ask("target", "function", ("a.rs", 0, 3));
    let snapshot = worktree.snapshot();
    let stopped = usages(&dir, &snapshot, &query, USAGE_TIME, &|| true).unwrap();
    assert_eq!(stopped.truncated.as_deref(), Some("time"));
    assert!(stopped.usages.is_empty());
}

#[test]
fn a_long_line_is_cut_around_the_match_and_the_range_follows() {
    let text = format!("    {}target();\n", "x".repeat(600));
    let start = text.find("target").unwrap();
    let usage = usage_row("a.rs", &text, &(start..start + 6), 0).unwrap();
    assert_eq!(usage.column as usize, start);
    assert!(usage.line_text.chars().count() <= 400);
    let (from, to) = usage.range;
    let found: String = usage
        .line_text
        .chars()
        .skip(from as usize)
        .take((to - from) as usize)
        .collect();
    assert_eq!(found, "target");
}
