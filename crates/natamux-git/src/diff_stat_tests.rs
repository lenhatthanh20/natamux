use super::*;
use crate::exec::thread_spawn_count;
use crate::test_support::{TempDir, run_git, test_repo};
use crate::worktrees::{WorktreeBranch, add_worktree};
use std::path::PathBuf;

const BRANCH: &str = "natamux/t-0001-example";

fn counts(added: u64, removed: u64) -> LineCounts {
    LineCounts {
        added: Some(added),
        removed: Some(removed),
    }
}

fn z(items: &[&str]) -> String {
    items.join("\0")
}

fn stat(files: u64, added: u64, removed: u64) -> DiffStat {
    DiffStat {
        files,
        added,
        removed,
    }
}

// Ten lines that differ from file to file, so git pairs a rename with the right file.
fn lines(name: &str) -> String {
    (1..=10).map(|line| format!("{name} {line}\n")).collect()
}

// A worktree on a new branch from `main`, which has `keep.txt`, `move.txt`, `gone.txt` and
// `logo.bin`.
fn worktree_on_files() -> (TempDir, PathBuf) {
    let (root, repo) = test_repo();
    for name in ["keep.txt", "move.txt", "gone.txt"] {
        std::fs::write(repo.join(name), lines(name)).unwrap();
    }
    std::fs::write(repo.join("logo.bin"), [0u8, 1, 2]).unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "files"]);
    let path = root.path().join("worktrees").join("T-0001");
    add_worktree(&repo, &path, BRANCH, WorktreeBranch::New(None)).unwrap();
    (root, path)
}

fn append(path: &Path, name: &str, line: &str) {
    let mut text = std::fs::read_to_string(path.join(name)).unwrap();
    text.push_str(line);
    std::fs::write(path.join(name), text).unwrap();
}

// The read before the split: one `git diff --numstat <from> --`, summed by line.
fn one_diff(path: &Path, base: Option<&str>) -> DiffStat {
    let mut args = vec!["diff", "--numstat"];
    match base {
        Some(base) => args.extend(["--merge-base", base]),
        None => args.push("HEAD"),
    }
    args.push("--");
    let mut stat = DiffStat::default();
    for line in run_git(path, &args).split('\n') {
        let mut fields = line.split('\t');
        let (Some(added), Some(removed)) = (fields.next(), fields.next()) else {
            continue;
        };
        stat.files += 1;
        stat.added += added.parse().unwrap_or(0);
        stat.removed += removed.parse().unwrap_or(0);
    }
    stat
}

// Compares with the single diff with and without a base; gives the result against `main`.
fn same_as_one_diff(path: &Path) -> DiffStat {
    for base in [Some("main"), None] {
        let split = read_diff_stat(path, base).unwrap();
        assert_eq!(split, one_diff(path, base), "base {base:?}");
    }
    read_diff_stat(path, Some("main")).unwrap()
}

#[test]
fn counts_a_change_only_in_a_commit() {
    let (_root, path) = worktree_on_files();
    append(&path, "keep.txt", "new\n");
    run_git(&path, &["commit", "-am", "change"]);
    assert_eq!(same_as_one_diff(&path), stat(1, 1, 0));
}

#[test]
fn counts_a_change_only_staged() {
    let (_root, path) = worktree_on_files();
    append(&path, "keep.txt", "new\n");
    run_git(&path, &["add", "keep.txt"]);
    assert_eq!(same_as_one_diff(&path), stat(1, 1, 0));
}

#[test]
fn counts_a_change_only_in_the_worktree() {
    let (_root, path) = worktree_on_files();
    append(&path, "keep.txt", "new\n");
    assert_eq!(same_as_one_diff(&path), stat(1, 1, 0));
}

#[test]
fn counts_a_file_changed_in_a_commit_and_again_in_the_worktree_once() {
    let (_root, path) = worktree_on_files();
    append(&path, "keep.txt", "added\n");
    run_git(&path, &["commit", "-am", "change"]);
    // The committed line goes again, and the first line changes.
    let text = lines("keep.txt").replacen("keep.txt 1\n", "first\n", 1);
    std::fs::write(path.join("keep.txt"), text).unwrap();
    assert_eq!(same_as_one_diff(&path), stat(1, 1, 1));
}

#[test]
fn counts_nothing_for_a_line_added_in_a_commit_and_removed_in_the_worktree() {
    let (_root, path) = worktree_on_files();
    append(&path, "keep.txt", "added\n");
    run_git(&path, &["commit", "-am", "change"]);
    std::fs::write(path.join("keep.txt"), lines("keep.txt")).unwrap();
    assert_eq!(same_as_one_diff(&path), stat(0, 0, 0));
}

#[test]
fn counts_a_file_renamed_in_a_commit_then_edited_as_one_rename() {
    let (_root, path) = worktree_on_files();
    run_git(&path, &["mv", "move.txt", "moved.txt"]);
    run_git(&path, &["commit", "-m", "rename"]);
    append(&path, "moved.txt", "new\n");
    assert_eq!(same_as_one_diff(&path), stat(1, 1, 0));
}

#[test]
fn counts_a_file_deleted_in_the_worktree() {
    let (_root, path) = worktree_on_files();
    std::fs::remove_file(path.join("gone.txt")).unwrap();
    assert_eq!(same_as_one_diff(&path), stat(1, 0, 10));
}

#[test]
fn counts_a_new_staged_file() {
    let (_root, path) = worktree_on_files();
    std::fs::write(path.join("new.txt"), "a\nb\n").unwrap();
    run_git(&path, &["add", "new.txt"]);
    assert_eq!(same_as_one_diff(&path), stat(1, 2, 0));
}

#[test]
fn counts_a_binary_file_without_lines() {
    let (_root, path) = worktree_on_files();
    std::fs::write(path.join("logo.bin"), [0u8, 1, 3]).unwrap();
    run_git(&path, &["commit", "-am", "logo"]);
    std::fs::write(path.join("logo.bin"), [0u8, 1, 4]).unwrap();
    assert_eq!(same_as_one_diff(&path), stat(1, 0, 0));
}

#[test]
fn counts_paths_with_a_space_a_tab_a_newline_an_accent_or_a_glob() {
    let (_root, path) = worktree_on_files();
    let mut names = vec!["a space.txt", "naïve.txt", "star[1].txt", "star1.txt"];
    // Windows file names cannot hold a tab or a line break.
    if !cfg!(windows) {
        names.extend(["tab\there.txt", "new\nline.txt"]);
    }
    for name in &names {
        // A line break in the content would add lines to count.
        std::fs::write(path.join(name), lines(&name.replace('\n', " "))).unwrap();
    }
    run_git(&path, &["add", "."]);
    run_git(&path, &["commit", "-m", "odd names"]);
    // In the commit and the worktree both, so the third diff runs with these paths.
    for name in &names {
        append(&path, name, "new\n");
    }
    let files = names.len() as u64;
    assert_eq!(same_as_one_diff(&path), stat(files, files * 11, 0));
}

#[test]
fn runs_two_git_diffs_and_a_third_only_for_a_file_in_both() {
    let (_root, path) = worktree_on_files();
    append(&path, "keep.txt", "new\n");
    run_git(&path, &["commit", "-am", "change"]);
    append(&path, "move.txt", "new\n");
    let before = thread_spawn_count();
    read_diff_stat(&path, Some("main")).unwrap();
    assert_eq!(thread_spawn_count() - before, 2);

    append(&path, "keep.txt", "again\n");
    let before = thread_spawn_count();
    read_diff_stat(&path, Some("main")).unwrap();
    assert_eq!(thread_spawn_count() - before, 3);
}

#[test]
fn fails_like_before_in_a_repository_without_a_commit() {
    let root = TempDir::new("no-head");
    let dir = root.path().join("repo");
    std::fs::create_dir(&dir).unwrap();
    run_git(&dir, &["init", "-b", "main"]);
    assert!(read_diff_stat(&dir, None).is_err());
}

#[test]
fn reads_the_old_path_of_a_rename() {
    let records = numstat_records(&z(&["1\t2\ta.ts", "0\t0\t", "old.ts", "new.ts", ""]));
    let paths: Vec<(&str, Option<&str>)> = records
        .iter()
        .map(|record| (record.path.as_str(), record.old_path.as_deref()))
        .collect();
    assert_eq!(paths, vec![("a.ts", None), ("new.ts", Some("old.ts"))]);
}

#[test]
fn merges_each_path_once_and_takes_the_exact_counts_for_a_path_in_both() {
    let staged = [
        "3\t1\ta.ts",
        "1\t0\t",
        "old.ts",
        "new.ts",
        "-\t-\tlogo.png",
        "4\t0\tsame.ts",
        "",
    ];
    let staged = numstat_records(&z(&staged));
    let changed = parse_numstat_z(&z(&["2\t0\tnew.ts", "5\t5\tb.ts", "0\t4\tsame.ts", ""]));
    let chunks = paths_in_both(&staged, &changed, MAX_PATHSPEC_BYTES);
    assert_eq!(chunks, vec![vec!["new.ts", "old.ts", "same.ts"]]);
    let both = chunks.concat();
    // `same.ts` is back to the base, so the exact diff leaves it out.
    let exact = HashMap::from([("new.ts".to_string(), counts(3, 0))]);

    // a.ts 3/1, new.ts 3/0, logo.png binary, b.ts 5/5.
    assert_eq!(merge_stat(&staged, &changed, &both, &exact), stat(4, 11, 6));
}

#[test]
fn splits_the_paths_in_both_into_chunks_and_keeps_a_rename_with_its_old_path() {
    let staged = ["1\t0\ta.ts", "1\t0\t", "old.ts", "new.ts", "1\t0\tb.ts", ""];
    let staged = numstat_records(&z(&staged));
    let changed = parse_numstat_z(&z(&["1\t0\ta.ts", "1\t0\tnew.ts", "1\t0\tb.ts", ""]));
    // 4 + 6 + 6 + 4 bytes: the rename pair does not fit after `a.ts` in 12 bytes.
    let chunks = paths_in_both(&staged, &changed, 12);
    assert_eq!(
        chunks,
        vec![vec!["a.ts"], vec!["new.ts", "old.ts"], vec!["b.ts"]]
    );
}

#[test]
fn reads_the_files_in_both_with_one_git_diff_per_chunk() {
    let (_root, path) = worktree_on_files();
    for name in ["keep.txt", "move.txt"] {
        append(&path, name, "new\n");
    }
    run_git(&path, &["commit", "-am", "change"]);
    for name in ["keep.txt", "move.txt"] {
        append(&path, name, "again\n");
    }
    // A 1-byte limit puts each path in its own chunk: the two diffs and one per path.
    let before = thread_spawn_count();
    let split = read_diff_stat_in_chunks(&path, Some("main"), 1).unwrap();
    assert_eq!(thread_spawn_count() - before, 4);
    assert_eq!(split, one_diff(&path, Some("main")));
    assert_eq!(split, stat(2, 4, 0));
}

#[test]
fn merges_nothing_into_an_empty_stat() {
    let none = HashMap::new();
    assert_eq!(merge_stat(&[], &none, &[], &none), stat(0, 0, 0));
}
