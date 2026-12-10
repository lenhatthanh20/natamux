use std::fs::{create_dir, create_dir_all, write};
use std::path::PathBuf;

use natamux_git::test_support::{TempDir, test_repo};

use super::*;

/// An empty git repository: the search lists files with git.
fn setup() -> (TempDir, PathBuf) {
    test_repo()
}

fn query(term: &str) -> SearchQuery {
    SearchQuery {
        term: term.into(),
        ..SearchQuery::default()
    }
}

fn never() -> bool {
    false
}

fn run(root: &Path, query: &SearchQuery) -> SearchAnswer {
    search(root, query, 100, &never).unwrap()
}

fn paths(answer: &SearchAnswer) -> Vec<&str> {
    answer.files.iter().map(|file| file.path.as_str()).collect()
}

#[test]
fn finds_one_row_per_line_with_lines_columns_and_byte_offsets() {
    let (_dir, root) = setup();
    write(root.join("a.rs"), "let foo = 1;\nfoo(foo);\n").unwrap();

    let answer = run(&root, &query("foo"));

    assert_eq!((answer.match_count, answer.file_count), (3, 1));
    assert_eq!(answer.truncated, None);
    let file = &answer.files[0];
    assert_eq!(file.version, version_of(b"let foo = 1;\nfoo(foo);\n"));
    assert_eq!(file.match_count, 3);
    assert_eq!(
        file.matches,
        [
            LineMatch {
                line: 1,
                column: 5,
                start: 4,
                end: 7,
                line_start: 0,
                line_text: "let foo = 1;".into(),
                ranges: vec![(4, 7)],
                starts: vec![4],
            },
            LineMatch {
                line: 2,
                column: 1,
                start: 13,
                end: 16,
                line_start: 13,
                line_text: "foo(foo);".into(),
                ranges: vec![(0, 3), (4, 7)],
                starts: vec![13, 17],
            },
        ]
    );
}

#[test]
fn skips_ignored_binary_large_and_not_utf8_files() {
    let (_dir, root) = setup();
    write(root.join(".gitignore"), "out.txt\n").unwrap();
    write(root.join("out.txt"), "foo").unwrap();
    write(root.join(".git").join("foo.txt"), "foo").unwrap();
    write(root.join("bin.dat"), b"foo\0bar").unwrap();
    write(root.join("latin.txt"), b"foo \xe9").unwrap();
    let big = format!("foo{}", "a".repeat(MAX_FILE_BYTES as usize));
    write(root.join("big.txt"), big).unwrap();
    write(root.join("keep.txt"), "foo").unwrap();

    assert_eq!(paths(&run(&root, &query("foo"))), ["keep.txt"]);
}

#[cfg(unix)]
#[test]
fn skips_a_link_that_leaves_the_worktree() {
    let (dir, root) = setup();
    let secret = dir.path().join("secret.txt");
    write(&secret, "foo").unwrap();
    std::os::unix::fs::symlink(&secret, root.join("secret.txt")).unwrap();
    write(root.join("keep.txt"), "foo").unwrap();

    assert_eq!(paths(&run(&root, &query("foo"))), ["keep.txt"]);
}

#[test]
fn keeps_to_the_folder_and_the_file_mask() {
    let (_dir, root) = setup();
    create_dir_all(root.join("src").join("deep")).unwrap();
    create_dir(root.join("srcx")).unwrap();
    for path in [
        "src/a.rs",
        "src/deep/b.rs",
        "src/a_tests.rs",
        "src/readme.md",
        "srcx/a.rs",
        "c.rs",
    ] {
        write(root.join(path), "foo").unwrap();
    }
    let scoped = SearchQuery {
        folder: "src".into(),
        mask: "*.rs, !*_tests.rs".into(),
        ..query("foo")
    };

    let found = run(&root, &scoped);
    assert_eq!(paths(&found), ["src/a.rs", "src/deep/b.rs"]);
    let slash = SearchQuery {
        folder: "src/".into(),
        ..scoped
    };
    assert_eq!(paths(&run(&root, &slash)).len(), 2);
    let no_md = SearchQuery {
        mask: "!*.md".into(),
        ..query("foo")
    };
    assert_eq!(paths(&run(&root, &no_md)).len(), 5);
}

#[test]
fn a_missing_folder_finds_nothing_and_a_folder_that_leaves_is_refused() {
    let (_dir, root) = setup();
    write(root.join("a.rs"), "foo").unwrap();
    let missing = SearchQuery {
        folder: "nope".into(),
        ..query("foo")
    };
    assert_eq!(run(&root, &missing), SearchAnswer::default());

    for folder in ["..", "../x", "/etc", ".git", "src/../..", "./src"] {
        let bad = SearchQuery {
            folder: folder.into(),
            ..query("foo")
        };
        let answer = search(&root, &bad, 100, &never);
        assert!(
            matches!(answer, Err(WorkspaceError::BadRequest(_))),
            "{folder}"
        );
    }
}

#[test]
fn returns_1000_rows_at_most_but_counts_every_match() {
    let (_dir, root) = setup();
    write(root.join("a.txt"), "foo\n".repeat(1005)).unwrap();
    write(root.join("b.txt"), "foo\n").unwrap();

    let answer = run(&root, &query("foo"));

    assert_eq!(answer.truncated, Some(Truncated::Matches));
    assert_eq!(paths(&answer), ["a.txt"]);
    assert_eq!(answer.files[0].matches.len(), MAX_LINES);
    assert_eq!(answer.files[0].match_count, 1005);
}

#[test]
fn says_when_the_file_list_was_cut_or_the_search_was_stopped() {
    let (_dir, root) = setup();
    write(root.join("a.txt"), "foo").unwrap();
    write(root.join("b.txt"), "foo").unwrap();

    let cut = search(&root, &query("foo"), 1, &never).unwrap();
    assert_eq!(cut.truncated, Some(Truncated::Files));
    assert_eq!(paths(&cut), ["a.txt"]);

    let stopped = search(&root, &query("foo"), 100, &|| true).unwrap();
    assert_eq!(stopped.truncated, Some(Truncated::Time));
    assert!(stopped.files.is_empty());
}

#[test]
fn a_crlf_line_has_no_line_end_and_columns_count_chars() {
    let text = "x foo\r\nhé foo\r\n";
    let found = find_ranges(text, "foo", FindOptions::default()).unwrap();
    let (rows, left_out) = line_matches(text, &found, 10);

    assert!(!left_out);
    assert_eq!(rows[0].line_text, "x foo");
    assert_eq!((rows[1].line, rows[1].column), (2, 4));
    assert_eq!(rows[1].line_text, "hé foo");
    assert_eq!((rows[1].line_start, rows[1].start), (7, 11));
    assert_eq!(rows[1].ranges, [(3, 6)]);
}

#[test]
fn cuts_a_long_line_around_its_first_match() {
    let text = format!("{}foo{}", "a".repeat(1000), "b".repeat(1000));
    let found = find_ranges(&text, "foo", FindOptions::default()).unwrap();
    let (rows, _) = line_matches(&text, &found, 10);

    assert_eq!(rows[0].column, 1001);
    assert_eq!(rows[0].line_text.chars().count(), MAX_LINE_CHARS);
    assert_eq!(rows[0].ranges, [(100, 103)]);
}

#[test]
fn a_match_over_two_lines_shows_on_its_first_line() {
    let options = FindOptions {
        regex: true,
        ..FindOptions::default()
    };
    let found = find_ranges("ab\ncd\n", r"b\nc", options).unwrap();
    let (rows, _) = line_matches("ab\ncd\n", &found, 10);

    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].line_text, "ab");
    assert_eq!(rows[0].ranges, [(1, 2)]);
    assert_eq!(rows[0].starts, [1]);
}
