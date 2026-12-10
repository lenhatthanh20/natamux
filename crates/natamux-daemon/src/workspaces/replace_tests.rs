use std::fs::{create_dir, read, read_to_string, write};
use std::path::PathBuf;

use natamux_git::file_diff::MAX_FILE_BYTES;
use natamux_git::test_support::TempDir;
use natamux_proto::workspaces::search::SearchQuery;

use super::*;
use crate::workspaces::files::version_of;

fn setup() -> (TempDir, PathBuf) {
    let base = TempDir::new("replace");
    let root = base.path().join("worktree");
    create_dir(&root).unwrap();
    (base, root)
}

fn request(term: &str, with: &str, files: Vec<ReplaceFile>) -> ReplaceRequest {
    ReplaceRequest {
        query: SearchQuery {
            term: term.into(),
            ..SearchQuery::default()
        },
        with: with.into(),
        preserve_case: false,
        files,
    }
}

/// A file as the search read it: its path, the version of `text`, the starts to replace.
fn asked(path: &str, text: &str, starts: Option<Vec<u64>>) -> ReplaceFile {
    ReplaceFile {
        path: path.into(),
        version: version_of(text.as_bytes()),
        starts,
    }
}

fn written(path: &str, text: &str, replaced: u32) -> ReplacedFile {
    ReplacedFile {
        path: path.into(),
        replaced,
        version: Some(version_of(text.as_bytes())),
        skipped: None,
    }
}

fn skipped(path: &str, why: Skipped) -> ReplacedFile {
    ReplacedFile {
        path: path.into(),
        replaced: 0,
        version: None,
        skipped: Some(why),
    }
}

fn on_disk(root: &Path, path: &str) -> String {
    read_to_string(root.join(path)).unwrap()
}

#[test]
fn replaces_every_match_and_answers_the_new_version() {
    let (_dir, root) = setup();
    write(root.join("a.rs"), "foo Foo\nfoo\n").unwrap();
    let file = asked("a.rs", "foo Foo\nfoo\n", None);

    let answer = replace(&root, &request("foo", "bar", vec![file]));

    assert_eq!(answer.files, [written("a.rs", "bar bar\nbar\n", 3)]);
    assert_eq!(on_disk(&root, "a.rs"), "bar bar\nbar\n");
}

#[test]
fn replaces_only_the_matches_whose_start_was_sent() {
    let (_dir, root) = setup();
    write(root.join("a.rs"), "foo foo\nfoo\n").unwrap();
    let file = asked("a.rs", "foo foo\nfoo\n", Some(vec![4]));

    let answer = replace(&root, &request("foo", "bar", vec![file]));

    assert_eq!(answer.files, [written("a.rs", "foo bar\nfoo\n", 1)]);
    let file = asked("a.rs", "foo bar\nfoo\n", Some(Vec::new()));
    let answer = replace(&root, &request("foo", "bar", vec![file]));
    assert_eq!(answer.files, [written("a.rs", "foo bar\nfoo\n", 0)]);
}

#[test]
fn keeps_the_case_of_each_match_unless_regex_is_on() {
    let (_dir, root) = setup();
    write(root.join("a.rs"), "foo Foo FOO").unwrap();
    let file = asked("a.rs", "foo Foo FOO", None);
    let mut keep = request("foo", "bar", vec![file]);
    keep.preserve_case = true;

    replace(&root, &keep);
    assert_eq!(on_disk(&root, "a.rs"), "bar Bar BAR");

    let file = asked("a.rs", "bar Bar BAR", None);
    let mut regex = request("bar", "baz", vec![file]);
    regex.preserve_case = true;
    regex.query.regex = true;
    replace(&root, &regex);
    assert_eq!(on_disk(&root, "a.rs"), "baz baz baz");
}

#[test]
fn a_regex_replacement_names_its_groups() {
    let (_dir, root) = setup();
    write(root.join("a.rs"), "user_id").unwrap();
    let file = asked("a.rs", "user_id", None);
    let mut groups = request(r"(\w+)_id", "${1}Id", vec![file]);
    groups.query.regex = true;

    replace(&root, &groups);

    assert_eq!(on_disk(&root, "a.rs"), "userId");
}

#[test]
fn keeps_crlf_line_ends() {
    let (_dir, root) = setup();
    write(root.join("a.txt"), "foo\r\nfoo\r\n").unwrap();
    let file = asked("a.txt", "foo\r\nfoo\r\n", None);

    replace(&root, &request("foo", "bar", vec![file]));

    assert_eq!(read(root.join("a.txt")).unwrap(), b"bar\r\nbar\r\n");
}

#[test]
fn leaves_a_file_that_changed_since_the_search() {
    let (_dir, root) = setup();
    write(root.join("a.rs"), "foo, changed").unwrap();
    let file = asked("a.rs", "foo", None);

    let answer = replace(&root, &request("foo", "bar", vec![file]));

    assert_eq!(answer.files, [skipped("a.rs", Skipped::Changed)]);
    assert_eq!(on_disk(&root, "a.rs"), "foo, changed");
}

#[test]
fn leaves_a_file_whose_new_text_would_be_too_large() {
    let (_dir, root) = setup();
    let text = format!("foo{}", "a".repeat(MAX_FILE_BYTES as usize - 3));
    write(root.join("big.txt"), &text).unwrap();
    let file = asked("big.txt", &text, None);

    let answer = replace(&root, &request("foo", "foo and more", vec![file]));

    assert_eq!(answer.files, [skipped("big.txt", Skipped::TooLarge)]);
    assert_eq!(on_disk(&root, "big.txt"), text);
}

#[test]
fn one_file_that_fails_never_stops_the_others() {
    let (_dir, root) = setup();
    write(root.join("bin.dat"), b"foo\0").unwrap();
    write(root.join("a.rs"), "foo").unwrap();
    let files = vec![
        asked("missing.rs", "foo", None),
        asked("bin.dat", "foo\0", None),
        asked("a.rs", "foo", None),
    ];

    let answer = replace(&root, &request("foo", "bar", files));

    assert_eq!(
        answer.files,
        [
            skipped("missing.rs", Skipped::Unreadable),
            skipped("bin.dat", Skipped::Unreadable),
            written("a.rs", "bar", 1),
        ]
    );
}

#[cfg(unix)]
#[test]
fn keeps_the_mode_and_never_writes_through_a_link_that_leaves() {
    use std::os::unix::fs::PermissionsExt;

    let (dir, root) = setup();
    let script = root.join("run.sh");
    write(&script, "echo foo\n").unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let secret = dir.path().join("secret.txt");
    write(&secret, "foo").unwrap();
    std::os::unix::fs::symlink(&secret, root.join("secret.txt")).unwrap();
    let files = vec![
        asked("run.sh", "echo foo\n", None),
        asked("secret.txt", "foo", None),
    ];

    let answer = replace(&root, &request("foo", "bar", files));

    assert_eq!(answer.files[1], skipped("secret.txt", Skipped::Unreadable));
    assert_eq!(on_disk(&root, "run.sh"), "echo bar\n");
    let mode = std::fs::metadata(&script).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o755);
    assert_eq!(read_to_string(&secret).unwrap(), "foo");
}
