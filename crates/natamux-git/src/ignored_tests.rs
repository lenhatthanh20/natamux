#![allow(clippy::unwrap_used)]

use super::*;
use crate::test_support::{TempDir, run_git, test_repo};

const OWN: [&str; 2] = [".natamux-task", ".claude/settings.local.json"];

fn write(repo: &Path, path: &str) {
    let file = repo.join(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, "x\n").unwrap();
}

/// A repository that ignores `patterns`, one a line.
fn repo_ignoring(patterns: &str) -> (TempDir, std::path::PathBuf) {
    let (root, repo) = test_repo();
    fs::write(repo.join(".gitignore"), patterns).unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "ignore"]);
    (root, repo)
}

#[test]
fn names_the_ignored_files_and_not_the_new_ones() {
    let (_root, repo) = repo_ignoring(".env\n*.sqlite\nlogs/\n");
    for path in [
        ".env",
        "data/dev base.sqlite",
        "logs/a.log",
        "logs/b.log",
        "new.txt",
    ] {
        write(&repo, path);
    }

    let found = ignored_files(&repo, &OWN).unwrap();

    assert_eq!(found.names, [".env", "data/dev base.sqlite", "logs/"]);
    assert_eq!(found.total, 3);
}

#[test]
fn leaves_out_build_folders_system_files_and_empty_folders() {
    let (_root, repo) = repo_ignoring("node_modules/\ntarget/\n.DS_Store\ntmp/\nbuild/\n");
    for path in [
        "node_modules/a/.env",
        "packages/app/node_modules/b.js",
        "target/debug/app",
        "src/.DS_Store",
        "packages/app/build/out.js",
    ] {
        write(&repo, path);
    }
    fs::create_dir(repo.join("tmp")).unwrap();
    // A virtual environment ignores itself: git names what is in it.
    write(&repo, ".venv/bin/python");
    fs::write(repo.join(".venv/.gitignore"), "*\n").unwrap();

    let found = ignored_files(&repo, &OWN).unwrap();

    assert_eq!(found, IgnoredFiles::default());
}

/// Regression: any `bin` or `build` above a file hid it, also a folder of sources that git tracks.
#[test]
fn names_an_ignored_file_in_a_build_folder_that_git_tracks() {
    let (_root, repo) = repo_ignoring(".env\n*.sqlite\ndist/\n");
    write(&repo, "bin/run");
    write(&repo, "build/icon");
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "sources"]);
    for path in ["bin/.env", "build/dev.sqlite", "build/dist/app.js"] {
        write(&repo, path);
    }

    let found = ignored_files(&repo, &OWN).unwrap();

    assert_eq!(found.names, ["bin/.env", "build/dev.sqlite"]);
    assert_eq!(found.total, 2);
}

#[test]
fn leaves_out_the_files_of_natamux_also_in_a_folder_ignored_as_a_whole() {
    let (_root, repo) = repo_ignoring(".natamux-task/\n.claude/\n");
    write(&repo, ".natamux-task/spec.md");
    write(&repo, ".claude/settings.local.json");
    let found = ignored_files(&repo, &OWN).unwrap();
    assert_eq!(found, IgnoredFiles::default());

    write(&repo, ".claude/notes.md");
    write(&repo, ".claude/skills/mine/SKILL.md");
    let found = ignored_files(&repo, &OWN).unwrap();
    assert_eq!(found.names, [".claude/notes.md", ".claude/skills/"]);
}

#[test]
fn names_five_and_counts_all() {
    let (_root, repo) = repo_ignoring("*.log\n");
    for number in 0..7 {
        write(&repo, &format!("{number}.log"));
    }

    let found = ignored_files(&repo, &OWN).unwrap();

    assert_eq!(found.names, ["0.log", "1.log", "2.log", "3.log", "4.log"]);
    assert_eq!(found.total, 7);
}

/// The target of a link stays when the worktree goes.
#[cfg(unix)]
#[test]
fn leaves_out_links() {
    let (root, repo) = repo_ignoring(".env\nshared\n");
    write(root.path(), "real.env");
    std::os::unix::fs::symlink(root.path().join("real.env"), repo.join(".env")).unwrap();
    std::os::unix::fs::symlink(root.path(), repo.join("shared")).unwrap();

    let found = ignored_files(&repo, &OWN).unwrap();

    assert_eq!(found, IgnoredFiles::default());
}

#[test]
fn fails_outside_a_repository() {
    let dir = TempDir::new("ignored-no-repo");
    assert!(ignored_files(dir.path(), &OWN).is_err());
}
