use std::path::PathBuf;

use super::*;
use crate::test_support::{TempDir, bare_origin, run_git, test_repo};

const PARENT: &str = "natamux/t-0001-parent";
const DEPENDENCY: &str = "natamux/t-0002-dependency";
const OWN: &str = "natamux/t-0003-own";

/// A worktree on `OWN`, cut from `PARENT`, which origin has. `side` is a second worktree, on no
/// branch, where the work of other people is made.
struct Fixture {
    root: TempDir,
    repo: PathBuf,
    worktree: PathBuf,
    side: PathBuf,
}

fn fixture() -> Fixture {
    let (root, repo) = test_repo();
    commit(&repo, "shared.txt", "start\n");
    run_git(&repo, &["branch", PARENT]);
    bare_origin(root.path());
    run_git(&repo, &["push", "--quiet", "origin", PARENT]);
    let worktree = root.path().join("own");
    let side = root.path().join("side");
    let (own, other) = (worktree.to_str().unwrap(), side.to_str().unwrap());
    let add = ["worktree", "add", "--no-track", "-b", OWN, own, PARENT];
    run_git(&repo, &add);
    run_git(&repo, &["worktree", "add", "--detach", other, PARENT]);
    Fixture {
        root,
        repo,
        worktree,
        side,
    }
}

fn write(cwd: &Path, name: &str, content: &str) {
    std::fs::write(cwd.join(name), content).unwrap();
}

fn read(cwd: &Path, name: &str) -> String {
    std::fs::read_to_string(cwd.join(name)).unwrap()
}

fn commit(cwd: &Path, name: &str, content: &str) {
    write(cwd, name, content);
    run_git(cwd, &["add", name]);
    run_git(cwd, &["commit", "--quiet", "-m", name]);
}

/// Origin's parent branch gets what `side` has. The copy in the repository is taken away, so
/// only a fetch can bring it.
fn push_side(f: &Fixture) {
    let target = format!("HEAD:refs/heads/{PARENT}");
    run_git(&f.side, &["push", "--quiet", "origin", &target]);
    let tracking = format!("refs/remotes/origin/{PARENT}");
    run_git(&f.side, &["update-ref", "-d", &tracking]);
}

fn origin_gets(f: &Fixture, name: &str, content: &str) {
    commit(&f.side, name, content);
    push_side(f);
}

/// The branch of a dependency, with two commits on one line of `api.txt`.
fn dependency_works(f: &Fixture) {
    run_git(&f.side, &["switch", "--quiet", "-c", DEPENDENCY]);
    commit(&f.side, "api.txt", "first\n");
    commit(&f.side, "api.txt", "second\n");
    run_git(&f.side, &["switch", "--quiet", "--detach", PARENT]);
}

/// Origin's parent branch gets the work of the dependency as one new commit.
fn dependency_is_squashed(f: &Fixture) {
    run_git(&f.side, &["merge", "--squash", "--quiet", DEPENDENCY]);
    run_git(&f.side, &["commit", "--quiet", "-m", "squashed"]);
    push_side(f);
}

fn parent() -> WorkBranch {
    WorkBranch::Origin(PARENT.to_string())
}

fn dependency() -> WorkBranch {
    WorkBranch::Local(DEPENDENCY.to_string())
}

fn bring(f: &Fixture, branches: &[WorkBranch]) -> Vec<MergeOutcome> {
    merge_branches(&f.worktree, branches)
}

fn failure(outcomes: &[MergeOutcome]) -> &NotMerged {
    match outcomes {
        [MergeOutcome::NotMerged(failure)] => failure,
        other => panic!("{other:?}"),
    }
}

fn head(f: &Fixture) -> String {
    run_git(&f.worktree, &["rev-parse", "HEAD"])
}

fn status(f: &Fixture) -> String {
    run_git(&f.worktree, &["status", "--porcelain"])
}

fn head_parents(f: &Fixture) -> usize {
    let line = run_git(&f.worktree, &["rev-list", "--parents", "-n", "1", "HEAD"]);
    line.split_whitespace().count() - 1
}

fn config(f: &Fixture, name: &str, value: &str) {
    run_git(&f.repo, &["config", name, value]);
}

fn hook(f: &Fixture, name: &str, body: &str) {
    let hooks = f.repo.join(".git").join("hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    let path = hooks.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

#[test]
fn merges_a_branch_that_went_another_way() {
    let f = fixture();
    commit(&f.worktree, "own.txt", "own\n");
    origin_gets(&f, "theirs.txt", "theirs\n");

    assert_eq!(bring(&f, &[parent()]), [MergeOutcome::Merged]);

    assert_eq!(head_parents(&f), 2);
    assert_eq!(status(&f), "");
    assert_eq!(read(&f.worktree, "own.txt"), "own\n");
    assert_eq!(read(&f.worktree, "theirs.txt"), "theirs\n");
    assert_eq!(bring(&f, &[parent()]), [MergeOutcome::AlreadyIn]);
}

#[test]
fn fast_forwards_a_branch_without_commits_of_its_own() {
    let f = fixture();
    origin_gets(&f, "theirs.txt", "theirs\n");

    assert_eq!(bring(&f, &[parent()]), [MergeOutcome::FastForwarded]);

    assert_eq!(head_parents(&f), 1);
    assert_eq!(read(&f.worktree, "theirs.txt"), "theirs\n");
}

#[test]
fn undoes_a_merge_with_conflicts_and_lists_the_files() {
    let f = fixture();
    commit(&f.worktree, "a b.txt", "own\n");
    commit(&f.worktree, "shared.txt", "own\n");
    commit(&f.side, "a b.txt", "theirs\n");
    commit(&f.side, "clean.txt", "theirs\n");
    origin_gets(&f, "shared.txt", "theirs\n");
    write(&f.worktree, "notes.txt", "mine\n");
    let before = (head(&f), status(&f));

    let outcomes = bring(&f, &[parent(), dependency()]);

    assert_eq!(outcomes[1], MergeOutcome::NotTried);
    let failure = failure(&outcomes[..1]);
    assert_eq!(failure.cause, NotMergedCause::Conflict);
    assert_eq!(failure.files, ["a b.txt", "shared.txt"]);
    assert_eq!((head(&f), status(&f)), before);
    assert!(!merge_is_open(&f.worktree));
    assert_eq!(read(&f.worktree, "a b.txt"), "own\n");
    assert_eq!(read(&f.worktree, "shared.txt"), "own\n");
    assert_eq!(read(&f.worktree, "notes.txt"), "mine\n");
    assert!(!f.worktree.join("clean.txt").exists());
}

#[test]
fn a_fast_forward_keeps_local_changes_and_stops_when_they_are_in_the_way() {
    let f = fixture();
    origin_gets(&f, "theirs.txt", "theirs\n");
    write(&f.worktree, "shared.txt", "not committed\n");
    assert_eq!(bring(&f, &[parent()]), [MergeOutcome::FastForwarded]);
    assert_eq!(read(&f.worktree, "shared.txt"), "not committed\n");

    origin_gets(&f, "shared.txt", "theirs\n");
    let before = (head(&f), status(&f));
    let outcomes = bring(&f, &[parent()]);

    assert_eq!(failure(&outcomes).cause, NotMergedCause::Dirty);
    assert_eq!((head(&f), status(&f)), before);
    assert_eq!(read(&f.worktree, "shared.txt"), "not committed\n");
}

#[test]
fn does_not_try_a_real_merge_in_a_tree_with_local_changes() {
    let f = fixture();
    commit(&f.worktree, "own.txt", "own\n");
    origin_gets(&f, "theirs.txt", "theirs\n");
    write(&f.worktree, "shared.txt", "not committed\n");
    let before = (head(&f), status(&f));

    let outcomes = bring(&f, &[parent()]);

    assert_eq!(failure(&outcomes).cause, NotMergedCause::Dirty);
    assert_eq!((head(&f), status(&f)), before);
    assert_eq!(read(&f.worktree, "shared.txt"), "not committed\n");
}

#[test]
fn never_overwrites_an_untracked_file() {
    let f = fixture();
    origin_gets(&f, "theirs.txt", "theirs\n");
    write(&f.worktree, "theirs.txt", "mine\n");
    let outcomes = bring(&f, &[parent()]);
    assert_eq!(failure(&outcomes).cause, NotMergedCause::Dirty);

    commit(&f.worktree, "own.txt", "own\n");
    let before = (head(&f), status(&f));
    let outcomes = bring(&f, &[parent()]);

    assert_eq!(failure(&outcomes).cause, NotMergedCause::Git);
    assert_eq!((head(&f), status(&f)), before);
    assert_eq!(read(&f.worktree, "theirs.txt"), "mine\n");
}

#[test]
fn leaves_a_merge_that_was_open_before() {
    let f = fixture();
    dependency_works(&f);
    commit(&f.worktree, "own.txt", "own\n");
    run_git(&f.worktree, &["merge", "--no-commit", DEPENDENCY]);
    origin_gets(&f, "theirs.txt", "theirs\n");
    let open = run_git(&f.worktree, &["rev-parse", "MERGE_HEAD"]);
    let before = (head(&f), status(&f));

    let outcomes = bring(&f, &[parent()]);

    assert_eq!(failure(&outcomes).cause, NotMergedCause::UnfinishedMerge);
    assert_eq!(run_git(&f.worktree, &["rev-parse", "MERGE_HEAD"]), open);
    assert_eq!((head(&f), status(&f)), before);
}

#[test]
fn needs_an_identity_only_for_a_merge_commit() {
    let f = fixture();
    // An empty name, not a missing one: the config of the person who runs the test may have one.
    config(&f, "user.name", "");
    origin_gets(&f, "theirs.txt", "theirs\n");
    assert_eq!(bring(&f, &[parent()]), [MergeOutcome::FastForwarded]);

    commit(&f.worktree, "own.txt", "own\n");
    origin_gets(&f, "more.txt", "theirs\n");
    let before = head(&f);
    let outcomes = bring(&f, &[parent()]);

    let failure = failure(&outcomes);
    assert_eq!(failure.cause, NotMergedCause::Git);
    assert!(failure.detail.contains("ident name"), "{failure:?}");
    assert_eq!((head(&f), status(&f)), (before, String::new()));
    assert!(!merge_is_open(&f.worktree));
}

#[test]
fn undoes_a_merge_that_a_hook_or_the_signing_refuses() {
    let f = fixture();
    commit(&f.worktree, "own.txt", "own\n");
    origin_gets(&f, "theirs.txt", "theirs\n");
    let before = head(&f);
    let refused = || {
        let outcomes = bring(&f, &[parent()]);
        assert_eq!((head(&f), status(&f)), (before.clone(), String::new()));
        assert!(!merge_is_open(&f.worktree));
        failure(&outcomes).clone()
    };

    hook(&f, "pre-merge-commit", "echo 'no merge today' >&2\nexit 1");
    let by_hook = refused();
    assert_eq!(by_hook.cause, NotMergedCause::Git);
    assert!(by_hook.detail.contains("no merge today"), "{by_hook:?}");

    hook(&f, "pre-merge-commit", "exit 0");
    config(&f, "gpg.format", "openpgp");
    config(&f, "gpg.program", "natamux-no-such-program");
    config(&f, "commit.gpgsign", "true");
    assert_eq!(refused().cause, NotMergedCause::Git);
}

#[test]
fn undoes_a_merge_that_runs_out_of_time_in_a_hook() {
    let f = fixture();
    commit(&f.worktree, "own.txt", "own\n");
    origin_gets(&f, "theirs.txt", "theirs\n");
    hook(&f, "pre-merge-commit", "sleep 12\necho end > ../hook-end");
    let before = head(&f);

    let outcomes = merge_within(&f.worktree, &[parent()], Duration::from_secs(6));

    assert_eq!(failure(&outcomes).cause, NotMergedCause::Git);
    assert_eq!(failure(&outcomes).detail, OUT_OF_TIME);
    // The hook lives on after the kill. Git must not go on with the merge when it ends.
    let end = f.root.path().join("hook-end");
    let started = Instant::now();
    while !end.exists() && started.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(200));
    }
    assert!(end.exists());
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!((head(&f), status(&f)), (before, String::new()));
    assert!(!merge_is_open(&f.worktree));
    assert!(!f.worktree.join("theirs.txt").exists());
}

#[test]
fn keeps_a_merge_whose_last_hook_runs_out_of_time() {
    let f = fixture();
    commit(&f.worktree, "own.txt", "own\n");
    origin_gets(&f, "theirs.txt", "theirs\n");
    hook(&f, "post-merge", "sleep 30");

    let outcomes = merge_within(&f.worktree, &[parent()], Duration::from_secs(8));

    assert_eq!(outcomes, [MergeOutcome::Merged]);
    assert_eq!(head_parents(&f), 2);
    assert_eq!(status(&f), "");
    assert!(!merge_is_open(&f.worktree));
}

#[test]
fn the_merge_settings_of_the_user_change_nothing() {
    let f = fixture();
    config(&f, "merge.ff", "only");
    config(&f, "merge.autoStash", "true");
    let stashes = || run_git(&f.worktree, &["stash", "list"]);
    origin_gets(&f, "shared.txt", "theirs\n");
    write(&f.worktree, "shared.txt", "not committed\n");
    let outcomes = bring(&f, &[parent()]);
    assert_eq!(failure(&outcomes).cause, NotMergedCause::Dirty);
    assert_eq!(read(&f.worktree, "shared.txt"), "not committed\n");
    assert_eq!(stashes(), "");

    write(&f.worktree, "shared.txt", "start\n");
    commit(&f.worktree, "own.txt", "own\n");

    assert_eq!(bring(&f, &[parent()]), [MergeOutcome::Merged]);
    assert_eq!(head_parents(&f), 2);
    assert_eq!(status(&f), "");
    assert_eq!(stashes(), "");
}

#[test]
fn without_an_origin_only_local_branches_come_in() {
    let f = fixture();
    dependency_works(&f);
    run_git(&f.repo, &["remote", "remove", "origin"]);

    assert_eq!(
        bring(&f, &[parent(), dependency()]),
        [MergeOutcome::NotOnOrigin, MergeOutcome::FastForwarded]
    );
}

#[test]
fn a_branch_that_origin_does_not_have_brings_nothing() {
    let f = fixture();
    let unknown = WorkBranch::Origin("natamux/t-0009-unknown".to_string());
    let before = head(&f);

    assert_eq!(bring(&f, &[unknown]), [MergeOutcome::NotOnOrigin]);
    assert_eq!(head(&f), before);
}

#[test]
fn a_failed_fetch_does_not_hold_the_local_branches() {
    let f = fixture();
    dependency_works(&f);
    std::fs::remove_dir_all(f.root.path().join("origin.git")).unwrap();

    let outcomes = bring(&f, &[parent(), dependency()]);

    assert_eq!(failure(&outcomes[..1]).cause, NotMergedCause::Fetch);
    assert_eq!(outcomes[1], MergeOutcome::FastForwarded);
}

#[test]
fn says_why_git_was_not_asked_to_merge() {
    let f = fixture();
    let outcomes = bring(&f, &[dependency()]);
    assert_eq!(failure(&outcomes).cause, NotMergedCause::Git);
    let gone = format!("The branch {DEPENDENCY} is gone");
    assert_eq!(failure(&outcomes).detail, gone);

    let outcomes = merge_branches(&f.side, &[parent()]);
    assert_eq!(failure(&outcomes).cause, NotMergedCause::Git);
    assert_eq!(failure(&outcomes).detail, "HEAD is not on a branch");

    let option = WorkBranch::Local("--upload-pack=x".to_string());
    assert_eq!(failure(&bring(&f, &[option])).cause, NotMergedCause::Git);
}

#[test]
fn takes_only_the_squash_commit_of_a_dependency_merged_before() {
    let f = fixture();
    dependency_works(&f);
    dependency_is_squashed(&f);
    commit(&f.worktree, "own.txt", "own\n");

    assert_eq!(bring(&f, &[parent()]), [MergeOutcome::Merged]);

    assert_eq!(read(&f.worktree, "api.txt"), "second\n");
    assert!(!is_ancestor(&f.worktree, DEPENDENCY, "HEAD"));
}

#[test]
fn takes_the_squash_commit_after_the_open_branch() {
    let f = fixture();
    dependency_works(&f);
    commit(&f.worktree, "own.txt", "own\n");
    assert_eq!(
        bring(&f, &[parent(), dependency()]),
        [MergeOutcome::AlreadyIn, MergeOutcome::Merged]
    );
    dependency_is_squashed(&f);

    assert_eq!(bring(&f, &[parent()]), [MergeOutcome::Merged]);

    assert_eq!(read(&f.worktree, "api.txt"), "second\n");
    assert_eq!(status(&f), "");
}

#[test]
fn the_squash_commit_conflicts_with_a_change_on_the_same_lines() {
    let f = fixture();
    dependency_works(&f);
    bring(&f, &[dependency()]);
    commit(&f.worktree, "api.txt", "own\n");
    dependency_is_squashed(&f);

    let outcomes = bring(&f, &[parent()]);

    let failure = failure(&outcomes);
    assert_eq!(failure.cause, NotMergedCause::Conflict);
    assert_eq!(failure.files, ["api.txt"]);
    assert_eq!(read(&f.worktree, "api.txt"), "own\n");
}

#[test]
fn takes_the_branch_after_its_squash_commit() {
    let f = fixture();
    dependency_works(&f);
    dependency_is_squashed(&f);
    commit(&f.worktree, "own.txt", "own\n");

    assert_eq!(
        bring(&f, &[parent(), dependency()]),
        [MergeOutcome::Merged, MergeOutcome::Merged]
    );

    assert_eq!(read(&f.worktree, "api.txt"), "second\n");
    assert_eq!(status(&f), "");
}

#[test]
fn the_branch_conflicts_when_other_work_followed_its_squash_commit() {
    let f = fixture();
    dependency_works(&f);
    dependency_is_squashed(&f);
    origin_gets(&f, "api.txt", "third\n");

    let outcomes = bring(&f, &[parent(), dependency()]);

    assert_eq!(outcomes[0], MergeOutcome::FastForwarded);
    let failure = failure(&outcomes[1..]);
    assert_eq!(failure.cause, NotMergedCause::Conflict);
    assert_eq!(failure.files, ["api.txt"]);
    // What came in before the conflict stays.
    assert_eq!(read(&f.worktree, "api.txt"), "third\n");
    assert_eq!(status(&f), "");
}
