#![allow(clippy::unwrap_used)]

use natamux_git::test_support::TempDir;
use natamux_proto::workspaces::symbols::SymbolHit;

use super::*;

fn hit(path: &str, row: u32, kind: &str) -> SymbolHit {
    SymbolHit {
        path: path.into(),
        row,
        column: 0,
        text: String::new(),
        kind: kind.into(),
        container: None,
        exact: false,
        line: None,
    }
}

#[test]
fn a_hit_gets_the_source_line_of_its_row() {
    let dir = TempDir::new("resolve-lines");
    let text = "<?php\nclass A {\n    public function save(int $a): void {\n    }\n}\n";
    std::fs::write(dir.path().join("a.php"), text).unwrap();
    let mut list = SymbolList {
        hits: vec![
            hit("a.php", 2, "method"),
            hit("a.php", 1, "class"),
            hit("a.php", 0, "file"),
            hit("gone.php", 0, "class"),
            hit("a.php", 40, "method"),
        ],
        truncated: false,
    };
    with_lines(dir.path(), &mut list);
    let lines: Vec<Option<&str>> = list.hits.iter().map(|h| h.line.as_deref()).collect();
    assert_eq!(
        lines,
        [
            Some("public function save(int $a): void"),
            Some("class A"),
            None,
            None,
            None
        ]
    );
}

#[test]
fn a_path_outside_the_worktree_gives_no_line() {
    let dir = TempDir::new("resolve-lines-outside");
    let mut list = SymbolList {
        hits: vec![hit("../x.php", 0, "class")],
        truncated: false,
    };
    with_lines(dir.path(), &mut list);
    assert_eq!(list.hits[0].line, None);
}
