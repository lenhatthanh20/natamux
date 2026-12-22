use super::*;
use crate::blame::read_blame;
use crate::changes::list_changes;
use crate::file_diff::read_file_diff;
use crate::test_support::{TempDir, commit_a_file, run_git, test_repo};
use crate::worktrees::{WorktreeBranch, add_worktree};
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, SystemTime};

const BRANCH: &str = "natamux/t-0001-example";
/// Git takes a file with a zero byte as binary.
const IMAGE: &str = "image\0one\n";

// Ten lines that differ from file to file, so git pairs a rename with the right file.
fn lines(name: &str) -> String {
    (1..=10).map(|line| format!("{name} {line}\n")).collect()
}

fn write(folder: &Path, name: &str, text: &str) {
    std::fs::write(folder.join(name), text).unwrap();
}

fn commit(folder: &Path, message: &str) {
    run_git(folder, &["add", "--all"]);
    run_git(folder, &["commit", "-m", message]);
}

// The repository, and a worktree on a new branch from `main`, which has five files.
fn repo_and_worktree() -> (TempDir, PathBuf, PathBuf) {
    let (root, repo) = test_repo();
    for name in ["keep.txt", "move.txt", "gone.txt", "same.txt"] {
        write(&repo, name, &lines(name));
    }
    write(&repo, "image.bin", IMAGE);
    commit(&repo, "files");
    let path = root.path().join("worktrees").join("T-0001");
    add_worktree(&repo, &path, BRANCH, WorktreeBranch::New(None)).unwrap();
    (root, repo, path)
}

/// Path, status letter, added and removed lines.
type Row<'a> = (&'a str, &'a str, Option<u64>, Option<u64>);

fn rows(changes: &[ChangeEntry]) -> Vec<Row<'_>> {
    changes
        .iter()
        .map(|change| {
            let letter = change.status.letter();
            (change.path.as_str(), letter, change.added, change.removed)
        })
        .collect()
}

fn parsed(output: &str) -> Vec<ChangeEntry> {
    let changes = parse_raw_numstat(output);
    changes.into_iter().map(|change| change.entry).collect()
}

/// A new time and the same bytes, as a formatter or a copied worktree leaves them.
fn touch(folder: &Path, name: &str) {
    let hour_ago = SystemTime::now() - Duration::from_secs(3600);
    let mut options = std::fs::File::options();
    let file = options.write(true).open(folder.join(name)).unwrap();
    file.set_modified(hour_ago).unwrap();
}

fn whole_branch(path: &Path) -> Vec<ChangeEntry> {
    let from = merge_base(path, "main").unwrap();
    list_branch_changes(path, &from).unwrap()
}

#[test]
fn reads_the_raw_records_then_the_counts() {
    let output = ":100644 100644 b68fde2 d3b03cc M\0a\tb.txt\0\
                  :100644 100644 d68dd40 db52bf9 R072\0old.txt\0new.txt\0\
                  :000000 100644 0000000 bdc955b A\0bin\0\
                  1\t2\ta\tb.txt\x003\t0\t\0old.txt\0new.txt\0-\t-\tbin\0";
    let changes = parsed(output);
    let expected: [Row; 3] = [
        ("a\tb.txt", "M", Some(1), Some(2)),
        ("new.txt", "R", Some(3), Some(0)),
        ("bin", "A", None, None),
    ];
    assert_eq!(rows(&changes), expected);
    assert_eq!(changes[1].original_path.as_deref(), Some("old.txt"));
    assert_eq!(parsed(""), vec![]);
}

#[test]
fn leaves_out_a_text_file_with_only_a_new_time_stamp() {
    let output = ":100644 100644 b68fde2 0000000 M\0same.txt\0\
                  :100644 100755 d68dd40 0000000 M\0run.sh\0\
                  :100644 100644 bdc955b 0000000 M\0image.bin\0\
                  0\t0\trun.sh\0-\t-\timage.bin\0";
    let expected: [Row; 2] = [
        ("run.sh", "M", Some(0), Some(0)),
        ("image.bin", "M", None, None),
    ];
    assert_eq!(rows(&parsed(output)), expected);
}

#[test]
fn lists_committed_staged_unstaged_and_untracked_work_once_each() {
    let (_root, repo, path) = repo_and_worktree();
    write(&path, "keep.txt", &(lines("keep.txt") + "committed\n"));
    write(&path, "committed.txt", "one\n");
    run_git(&path, &["mv", "move.txt", "moved.txt"]);
    run_git(&path, &["rm", "gone.txt"]);
    commit(&path, "work");
    // The base went on: its new commit is not the work of the branch.
    commit_a_file(&repo, "later.txt");

    let committed: [Row; 4] = [
        ("committed.txt", "A", Some(1), Some(0)),
        ("gone.txt", "D", Some(0), Some(10)),
        ("keep.txt", "M", Some(1), Some(0)),
        ("moved.txt", "R", Some(0), Some(0)),
    ];
    assert_eq!(list_changes(&path, true).unwrap(), vec![]);
    assert_eq!(rows(&whole_branch(&path)), committed);

    let kept = lines("keep.txt") + "committed\nnot committed\n";
    write(&path, "keep.txt", &kept);
    write(&path, "moved.txt", &(lines("move.txt") + "more\n"));
    write(&path, "staged.txt", "one\ntwo\n");
    run_git(&path, &["add", "staged.txt"]);
    write(&path, "untracked.txt", "one\ntwo\nthree\n");

    let changes = whole_branch(&path);
    let expected: [Row; 6] = [
        ("committed.txt", "A", Some(1), Some(0)),
        ("gone.txt", "D", Some(0), Some(10)),
        ("keep.txt", "M", Some(2), Some(0)),
        ("moved.txt", "R", Some(1), Some(0)),
        ("staged.txt", "A", Some(2), Some(0)),
        ("untracked.txt", "U", Some(3), Some(0)),
    ];
    assert_eq!(rows(&changes), expected);
    assert_eq!(changes[3].original_path.as_deref(), Some("move.txt"));
}

#[test]
fn leaves_out_a_file_put_back_as_it_was_in_the_base() {
    let (_root, _repo, path) = repo_and_worktree();
    write(&path, "keep.txt", "other\n");
    commit(&path, "work");
    write(&path, "keep.txt", &lines("keep.txt"));
    assert_eq!(whole_branch(&path), vec![]);
}

#[test]
fn leaves_out_a_binary_file_put_back_as_it_was_in_the_base() {
    let (_root, _repo, path) = repo_and_worktree();
    write(&path, "image.bin", "image\0two\n");
    commit(&path, "work");
    let expected: [Row; 1] = [("image.bin", "M", None, None)];
    assert_eq!(rows(&whole_branch(&path)), expected);
    write(&path, "image.bin", "image\0three\n");
    assert_eq!(rows(&whole_branch(&path)), expected);
    write(&path, "image.bin", IMAGE);
    assert_eq!(whole_branch(&path), vec![]);
}

#[test]
fn a_new_time_stamp_is_not_a_change() {
    let (_root, _repo, path) = repo_and_worktree();
    write(&path, "keep.txt", &(lines("keep.txt") + "committed\n"));
    commit(&path, "work");
    for name in ["keep.txt", "same.txt", "image.bin"] {
        touch(&path, name);
    }
    let expected: [Row; 1] = [("keep.txt", "M", Some(1), Some(0))];
    assert_eq!(rows(&whole_branch(&path)), expected);
}

#[cfg(unix)]
#[test]
fn a_change_of_the_mode_only_is_a_change() {
    use std::os::unix::fs::PermissionsExt;
    let (_root, _repo, path) = repo_and_worktree();
    for name in ["same.txt", "image.bin"] {
        let mode = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(path.join(name), mode).unwrap();
    }
    let changes = whole_branch(&path);
    let paths: Vec<&str> = changes.iter().map(|change| change.path.as_str()).collect();
    assert_eq!(paths, ["image.bin", "same.txt"]);
}

#[test]
fn a_deleted_file_that_is_there_again_is_modified() {
    let (_root, _repo, path) = repo_and_worktree();
    run_git(&path, &["rm", "gone.txt"]);
    commit(&path, "work");
    write(&path, "gone.txt", "again\n");
    let expected: [Row; 1] = [("gone.txt", "M", None, None)];
    assert_eq!(rows(&whole_branch(&path)), expected);
}

#[test]
fn shows_a_conflict_also_of_a_file_the_base_commit_does_not_have() {
    let (_root, repo, path) = repo_and_worktree();
    write(&path, "both.txt", "ours\n");
    commit(&path, "ours");
    write(&repo, "both.txt", "theirs\n");
    commit(&repo, "theirs");
    let merge = Command::new("git")
        .args(["merge", "main"])
        .current_dir(&path)
        .output()
        .unwrap();
    assert!(!merge.status.success());

    let from = merge_base(&path, "main").unwrap();
    let changes = list_branch_changes(&path, &from).unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].status, ChangeStatus::Conflict);
    let diff = read_file_diff(&path, &from, &changes[0]).unwrap();
    assert_eq!(diff.original, None);
    assert!(diff.modified.unwrap().contains("<<<<<<<"));
}

#[test]
fn the_old_side_comes_from_the_commit_where_the_branch_left_its_base() {
    let (_root, _repo, path) = repo_and_worktree();
    run_git(&path, &["mv", "move.txt", "moved.txt"]);
    write(&path, "moved.txt", &(lines("move.txt") + "committed\n"));
    commit(&path, "work");

    let from = merge_base(&path, "main").unwrap();
    let changes = list_branch_changes(&path, &from).unwrap();
    let diff = read_file_diff(&path, &from, &changes[0]).unwrap();
    assert_eq!(diff.original, Some(lines("move.txt")));
    assert_eq!(diff.modified, Some(lines("move.txt") + "committed\n"));

    let blame = read_blame(&path, "move.txt", Some(&from)).unwrap();
    assert_eq!(blame.commits[0].summary, "files");
}

#[test]
fn says_why_there_is_no_single_merge_base() {
    let (_root, repo, path) = repo_and_worktree();
    let ours = commit_a_file(&path, "ours.txt");
    let theirs = commit_a_file(&repo, "theirs.txt");
    // Each side merges the other's commit: both are merge bases then.
    run_git(&repo, &["merge", "--no-ff", "-m", "one", &ours]);
    run_git(&path, &["merge", "--no-ff", "-m", "two", &theirs]);
    let error = merge_base(&path, "main").unwrap_err().to_string();
    let expected = "This branch has more than one merge base with main";
    assert!(error.starts_with(expected), "{error}");

    let missing = merge_base(&path, "nope").unwrap_err().to_string();
    let expected = "Git found no commit where this branch left nope.";
    assert!(missing.starts_with(expected), "{missing}");
    assert!(merge_base(&path, "--all").is_err());
}
