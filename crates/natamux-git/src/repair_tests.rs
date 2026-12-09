use super::*;
use crate::graph::{fetch_origin_branch, fetch_origin_branch_report};
use crate::test_support::{bare_origin, commit_a_file, lose_tree_of, run_git, test_repo};

// A repository whose main (and origin/main) is at a commit with a lost tree, and an origin that
// still has it. Gives the folder guard, the repository and the commit.
fn lost_tree() -> (crate::test_support::TempDir, PathBuf, String) {
    let (root, repo) = test_repo();
    bare_origin(root.path());
    let commit = commit_a_file(&repo, "a.txt");
    run_git(&repo, &["push", "--quiet", "origin", "main"]);
    run_git(&repo, &["fetch", "--quiet", "origin"]);
    lose_tree_of(&repo, &commit);
    (root, repo, commit)
}

#[test]
fn knows_the_texts_of_a_missing_object() {
    let texts = [
        "git worktree failed: Preparing worktree (checking out 'qa/T-0070-refine')\nfatal: unable to read tree (0fbd130bd2b9fc97e8eb0e185c9db3001700f1ac)",
        "error: bad tree object HEAD",
        "fatal: bad object refs/remotes/origin/F26.12",
        "error: cannot read object 1234 'a.txt'",
        "fatal: Could not parse object 'abc'",
        "error: https://example.com/x.git did not send all necessary objects",
        "fatal: pack has 59 unresolved deltas",
    ];
    for text in texts {
        assert!(missing_objects(text), "{text}");
    }
    let others = [
        "fatal: a branch named 'x' already exists",
        "fatal: 'path' already exists",
        "fatal: invalid reference: origin/nope",
        "fatal: could not read Username for 'https://github.com'",
    ];
    for text in others {
        assert!(!missing_objects(text), "{text}");
    }
}

#[test]
fn a_whole_commit_has_a_readable_tree() {
    let (_root, repo) = test_repo();
    commit_a_file(&repo, "a.txt");

    assert!(tree_readable(&repo, "main"));
    assert!(!tree_readable(&repo, "nope"));
    assert!(!tree_readable(&repo, "--output=x"));
}

#[test]
fn a_commit_with_a_lost_tree_is_not_readable() {
    let (_root, repo, commit) = lost_tree();

    assert!(!tree_readable(&repo, &commit));
    assert!(!tree_readable(&repo, "refs/remotes/origin/main"));
}

#[test]
fn a_plain_fetch_does_not_repair_a_lost_tree_and_a_refetch_does() {
    let (_root, repo, commit) = lost_tree();

    run_git(&repo, &["fetch", "--quiet", "origin"]);
    assert!(!tree_readable(&repo, &commit));

    refetch_branch(&repo, "origin", "main").unwrap();

    assert!(tree_readable(&repo, &commit));
    assert!(tree_readable(&repo, "refs/remotes/origin/main"));
}

#[test]
fn refuses_a_branch_that_would_make_another_refspec() {
    let (_root, repo, _commit) = lost_tree();

    assert!(refetch_branch(&repo, "origin", "a:b").is_err());
    assert!(refetch_branch(&repo, "origin", "*").is_err());
    assert!(refetch_branch(&repo, "--upload-pack=x", "main").is_err());
}

#[test]
fn a_refetch_of_a_branch_origin_lacks_fails() {
    let (_root, repo, _commit) = lost_tree();

    assert!(refetch_branch(&repo, "origin", "nope").is_err());
}

#[test]
fn a_normal_clone_is_not_partial() {
    let (_root, repo) = test_repo();

    assert!(!is_partial_clone(&repo));
    run_git(&repo, &["config", "extensions.partialClone", "origin"]);
    assert!(is_partial_clone(&repo));
}

#[test]
fn a_worktree_shares_the_fetch_lock_of_its_repository() {
    let (root, repo) = test_repo();
    let (_other_root, other) = test_repo();
    let worktree = root.path().join("worktrees").join("T-0001");
    let path = worktree.to_string_lossy().into_owned();
    run_git(&repo, &["worktree", "add", "-q", "-b", "t-1", &path]);

    assert!(Arc::ptr_eq(
        &fetch_lock_of(&repo),
        &fetch_lock_of(&worktree)
    ));
    assert!(!Arc::ptr_eq(&fetch_lock_of(&repo), &fetch_lock_of(&other)));
}

#[test]
fn a_fetch_waits_for_the_one_running_in_the_same_repository() {
    let (_root, repo) = test_repo();
    let order = Arc::new(Mutex::new(Vec::new()));
    let (started, wait_started) = std::sync::mpsc::channel();

    let second = with_fetch_lock(&repo, || {
        let (other_repo, other_order) = (repo.clone(), Arc::clone(&order));
        let second = std::thread::spawn(move || {
            started.send(()).unwrap();
            with_fetch_lock(&other_repo, || other_order.lock().unwrap().push("second"));
        });
        wait_started.recv().unwrap();
        // The second fetch had the time to run now if the lock let it.
        std::thread::sleep(Duration::from_millis(100));
        order.lock().unwrap().push("first");
        second
    });
    second.join().unwrap();

    assert_eq!(*order.lock().unwrap(), ["first", "second"]);
}

#[test]
fn a_branch_of_origin_whose_files_were_lost_is_broken_not_known() {
    let (_root, repo, _commit) = lost_tree();

    let report = fetch_origin_branch_report(&repo, "main");

    assert!(!report.known);
    assert!(report.broken);
    assert!(!fetch_origin_branch(&repo, "main"));
    refetch_branch(&repo, "origin", "main").unwrap();
    let report = fetch_origin_branch_report(&repo, "main");
    assert!(report.known);
    assert!(!report.broken);
}
