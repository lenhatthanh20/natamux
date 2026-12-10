#![allow(clippy::unwrap_used)]

use super::*;
use crate::test_support::{run_git, test_repo};

#[test]
fn gives_the_tracked_files_only() {
    let (_root, repo) = test_repo();
    std::fs::create_dir_all(repo.join(".claude/agents")).unwrap();
    std::fs::write(repo.join(".mcp.json"), "{}").unwrap();
    std::fs::write(repo.join(".claude/agents/x.md"), "x").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "config"]);
    std::fs::write(repo.join(".cursor-hooks.json"), "{}").unwrap();

    let paths = [
        ".mcp.json",
        ".claude/agents",
        ".cursor-hooks.json",
        "missing",
    ]
    .map(String::from)
    .to_vec();
    let tracked = tracked_paths(&repo, &paths).unwrap();

    let want: HashSet<String> = [".mcp.json", ".claude/agents/x.md"]
        .map(String::from)
        .into_iter()
        .collect();
    assert_eq!(tracked, want);
}

#[test]
fn fails_outside_a_repository() {
    let dir = crate::test_support::TempDir::new("not-a-repo");
    assert!(tracked_paths(dir.path(), &[".mcp.json".into()]).is_err());
}

/// T-0402: Open a file by name lists tracked and new files, not ignored ones.
#[test]
fn lists_tracked_and_new_files_without_ignored_ones() {
    let (_root, repo) = test_repo();
    std::fs::create_dir_all(repo.join("src")).unwrap();
    std::fs::create_dir_all(repo.join("target")).unwrap();
    std::fs::write(repo.join(".gitignore"), "target/\n").unwrap();
    std::fs::write(repo.join("src/b.rs"), "").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "files"]);
    std::fs::write(repo.join("src/a.rs"), "").unwrap();
    std::fs::write(repo.join("target/out"), "").unwrap();

    let (files, truncated) = list_files(&repo, 100).unwrap();

    assert!(!truncated);
    assert!(files.contains(&"src/a.rs".to_owned()), "{files:?}");
    assert!(files.contains(&"src/b.rs".to_owned()), "{files:?}");
    assert!(!files.iter().any(|file| file.starts_with("target/")));
    let mut sorted = files.clone();
    sorted.sort();
    assert_eq!(files, sorted);

    let (few, truncated) = list_files(&repo, 1).unwrap();
    assert_eq!((few.len(), truncated), (1, true));
}

/// T-0434: the index reads blob ids, with a cap.
#[test]
fn staged_blobs_give_a_blob_id_per_tracked_file_and_obey_the_cap() {
    let (_root, repo) = test_repo();
    std::fs::write(repo.join("a.rs"), "fn a() {}\n").unwrap();
    std::fs::write(repo.join("b.rs"), "fn b() {}\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "two"]);
    let (files, truncated) = staged_blobs(&repo, 100).unwrap();
    let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
    assert!(names.contains(&"a.rs") && names.contains(&"b.rs"));
    assert!(!truncated);
    let want = run_git(&repo, &["rev-parse", "HEAD:a.rs"]);
    let found = files.iter().find(|(name, _)| name == "a.rs").unwrap();
    assert_eq!(found.1, want.trim());
    let (few, truncated) = staged_blobs(&repo, 1).unwrap();
    assert_eq!(few.len(), 1);
    assert!(truncated);
}
