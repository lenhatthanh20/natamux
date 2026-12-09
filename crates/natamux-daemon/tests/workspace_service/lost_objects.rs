//! A repository that lost git objects (T-0424: a lost pack left origin/main at a commit without
//! its files), and the branch a failed create leaves: the start is checked and downloaded again,
//! a failed create leaves nothing, and a left-over branch with no work gives way to the base.

use std::fs;

use natamux_core::security::{Egress, ForcedNetwork, NetworkSettings, force_network};
use natamux_git::test_support::{commit_a_file, lose_object, lose_tree_of};

use super::*;

const LEFT: &str = "qa/T-0001-fix-the-bug";

fn worktree_count(fx: &Fx) -> usize {
    let listed = run_git(&fx.repo, &["worktree", "list", "--porcelain"]);
    listed.matches("worktree ").count()
}

fn branch_exists(fx: &Fx, branch: &str) -> bool {
    let name = format!("refs/heads/{branch}");
    git_ok(&fx.repo, &["rev-parse", "--verify", "--quiet", &name])
}

fn head(task: &Task) -> String {
    let workspace = PathBuf::from(task.workspace.clone().unwrap());
    run_git(&workspace, &["rev-parse", "HEAD"])
        .trim()
        .to_string()
}

fn closed_network() -> ForcedNetwork {
    force_network(NetworkSettings {
        egress: Egress::Loopback,
        ..NetworkSettings::defaults(false)
    })
}

fn set_pattern(fx: &Fx, pattern: &str) {
    let text = json!({ "git": { "branchName": pattern } }).to_string();
    fs::write(fx.repo.join(".natamux.json"), text).unwrap();
}

// Main gets a commit with `file`, pushed to origin and followed by main. Gives the commit.
fn pushed_main(fx: &Fx, file: &str) -> String {
    bare_origin(fx.root.path());
    let commit = commit_a_file(&fx.repo, file);
    run_git(&fx.repo, &["push", "--quiet", "-u", "origin", "main"]);
    commit
}

// Origin still has everything; here the files of main's newest commit were lost.
fn lost_root_tree(fx: &Fx) -> String {
    let commit = pushed_main(fx, "a.txt");
    lose_tree_of(&fx.repo, &commit);
    commit
}

// Here only a folder of main's newest commit was lost: git reads the start, makes the branch,
// then fails in the checkout.
fn lost_folder(fx: &Fx) -> String {
    let commit = pushed_main(fx, "dir/a.txt");
    lose_object(&fx.repo, &format!("{commit}:dir"));
    commit
}

#[test]
fn downloads_a_start_whose_files_were_lost_again_and_makes_the_workspace() {
    let fx = Fx::new();
    let commit = lost_root_tree(&fx);

    let created = fx.with_workspace("Fix the bug");

    assert_eq!(head(&created), commit);
    let workspace = PathBuf::from(created.workspace.unwrap());
    assert!(workspace.join("a.txt").exists());
    let log = fx.log_lines();
    let line = "T-0001 workspace: fetch 0 ms, repair 0 ms, checkout 0 ms, ok";
    assert!(log.contains(&line.to_string()), "{log:?}");
}

#[test]
fn downloads_a_lost_folder_again_after_the_checkout_failed() {
    let fx = Fx::new();
    let commit = lost_folder(&fx);

    let created = fx.with_workspace("Fix the bug");

    assert_eq!(head(&created), commit);
    let workspace = PathBuf::from(created.workspace.unwrap());
    assert!(workspace.join("dir").join("a.txt").exists());
    let log = fx.log_lines();
    let line = "T-0001 workspace: fetch 0 ms, checkout 0 ms, repair 0 ms, checkout 0 ms, ok";
    assert!(log.contains(&line.to_string()), "{log:?}");
}

#[test]
fn a_create_that_cannot_download_the_lost_files_leaves_no_branch_and_says_how_to_repair() {
    let fx = Fx::new();
    lost_folder(&fx);
    let task = fx.task("Fix the bug");
    let _closed = closed_network();

    let made = fx.ws.create(&task.id, None, None);

    assert!(is_git(&made), "{made:?}");
    let text = error_text(made);
    assert!(text.contains("unable to read tree"), "{text}");
    assert!(
        text.contains("is missing git objects of origin/main"),
        "{text}"
    );
    assert!(text.contains("the network is closed"), "{text}");
    assert!(text.contains("fetch --refetch"), "{text}");
    assert!(text.contains("fsck --connectivity-only"), "{text}");
    assert!(!branch_exists(&fx, BRANCH));
    assert!(!fx.worktrees.join(&task.id).exists());
    assert_eq!(worktree_count(&fx), 1);
    assert_eq!(fx.workspace_of(&task.id), None);
}

// The report: a first create failed and left its branch; the next one checked that branch out
// and failed the same way for ever, whatever "Branch from" said.
#[test]
fn the_next_create_after_a_failed_one_starts_from_the_base_and_repairs() {
    let fx = Fx::new();
    set_pattern(&fx, "qa/{id}-{slug}");
    let commit = lost_folder(&fx);
    let task = fx.task("Fix the bug");
    {
        let _closed = closed_network();
        assert!(fx.ws.create(&task.id, Some("main"), None).is_err());
    }
    assert!(!branch_exists(&fx, LEFT));

    let created = fx.ws.create(&task.id, Some("main"), None).unwrap();

    assert_eq!(created.branch.as_deref(), Some(LEFT));
    assert_eq!(head(&created), commit);
}

#[test]
fn names_a_partial_clone_that_may_not_fetch_what_it_lacks() {
    let fx = Fx::new();
    lost_root_tree(&fx);
    run_git(&fx.repo, &["config", "extensions.partialClone", "origin"]);
    let _closed = closed_network();

    let text = error_text(fx.ws.create(&fx.task("Fix the bug").id, None, None));

    assert!(text.contains("is a partial clone"), "{text}");
    assert!(!branch_exists(&fx, BRANCH));
}

#[test]
fn a_start_with_no_remote_branch_is_not_downloaded_and_the_error_says_so() {
    let fx = Fx::new();
    let commit = commit_a_file(&fx.repo, "a.txt");
    run_git(&fx.repo, &["branch", "release"]);
    lose_tree_of(&fx.repo, &commit);

    let made = fx
        .ws
        .create(&fx.task("Fix the bug").id, Some("release"), None);

    let text = error_text(made);
    assert!(
        text.contains("git cannot read the files of release"),
        "{text}"
    );
    assert!(
        text.contains("no remote branch to download it from"),
        "{text}"
    );
    assert!(!branch_exists(&fx, BRANCH));
    let log = fx.log_lines();
    assert!(!log.iter().any(|line| line.contains("repair")), "{log:?}");
}

#[test]
fn a_named_branch_whose_files_were_lost_stays() {
    let fx = Fx::new();
    run_git(&fx.repo, &["checkout", "-q", "-b", "feature-x"]);
    let commit = commit_a_file(&fx.repo, "a.txt");
    run_git(&fx.repo, &["checkout", "-q", "main"]);
    lose_tree_of(&fx.repo, &commit);

    let made = fx
        .ws
        .create(&fx.task("Fix the bug").id, None, Some("feature-x"));

    let text = error_text(made);
    assert!(text.contains("refs/heads/feature-x"), "{text}");
    assert!(branch_exists(&fx, "feature-x"));
}

#[test]
fn a_left_over_branch_with_no_work_of_its_own_gives_way_to_the_base() {
    let fx = Fx::new();
    run_git(&fx.repo, &["branch", LEFT]);
    run_git(&fx.repo, &["checkout", "-q", "-b", "dev"]);
    let dev = commit_a_file(&fx.repo, "dev.txt");
    run_git(&fx.repo, &["checkout", "-q", "main"]);
    // After the commits: `commit_a_file` commits every file there is.
    set_pattern(&fx, "qa/{id}-{slug}");
    let task = fx.task("Fix the bug");

    let created = fx.ws.create(&task.id, Some("dev"), None).unwrap();

    assert_eq!(created.branch.as_deref(), Some(LEFT));
    assert_eq!(head(&created), dev);
    let log = fx.log_lines();
    let line = format!("T-0001 workspace: deleted the branch {LEFT} that a failed create left");
    assert!(log.contains(&line), "{log:?}");
}

#[test]
fn a_left_over_branch_with_work_of_its_own_is_checked_out_as_it_is() {
    let fx = Fx::new();
    run_git(&fx.repo, &["checkout", "-q", "-b", LEFT]);
    let work = commit_a_file(&fx.repo, "work.txt");
    run_git(&fx.repo, &["checkout", "-q", "main"]);
    run_git(&fx.repo, &["branch", "dev"]);
    set_pattern(&fx, "qa/{id}-{slug}");
    let task = fx.task("Fix the bug");

    let created = fx.ws.create(&task.id, Some("dev"), None).unwrap();

    assert_eq!(created.branch.as_deref(), Some(LEFT));
    assert_eq!(head(&created), work);
}

#[test]
fn a_left_over_branch_of_the_default_name_no_longer_blocks_the_create() {
    let fx = Fx::new();
    run_git(&fx.repo, &["branch", BRANCH]);
    let task = fx.task("Fix the bug");

    let created = fx.ws.create(&task.id, None, None).unwrap();

    assert_eq!(created.branch.as_deref(), Some(BRANCH));
}

#[test]
fn a_branch_a_worktree_holds_is_never_taken_as_left_over() {
    let fx = Fx::new();
    set_pattern(&fx, "qa/{id}-{slug}");
    let other = fx.root.path().join("other");
    run_git(
        &fx.repo,
        &["worktree", "add", "-q", "-b", LEFT, path_text(&other)],
    );

    let made = fx.ws.create(&fx.task("Fix the bug").id, None, None);

    assert!(is_conflict(&made), "{made:?}");
    assert!(branch_exists(&fx, LEFT));
}

#[test]
fn says_why_a_branch_of_origin_could_not_be_fetched() {
    let fx = Fx::new();
    let origin = bare_origin(fx.root.path());
    fs::remove_dir_all(&origin).unwrap();

    let made = fx
        .ws
        .create(&fx.task("Fix the bug").id, Some("origin/feature"), None);

    let text = error_text(made);
    assert!(
        text.starts_with("Could not reach origin (git fetch failed: "),
        "{text}"
    );
    assert!(text.ends_with(')'), "{text}");
}

#[test]
fn deleting_a_task_removes_the_branch_and_the_worktree_a_failed_create_left() {
    let fx = Fx::new();
    let task = fx.task("Fix the bug");
    // A create killed in its checkout: the branch and the worktree entry are there, the task
    // does not know them.
    let path = fx.worktrees.join(&task.id);
    run_git(
        &fx.repo,
        &["worktree", "add", "-q", "-b", BRANCH, path_text(&path)],
    );

    fx.ws.delete_task_and_workspace(&task.id, false).unwrap();

    assert!(!branch_exists(&fx, BRANCH));
    assert!(!path.exists());
    assert_eq!(worktree_count(&fx), 1);
}

#[test]
fn deleting_a_task_keeps_a_branch_of_its_name_that_has_work() {
    let fx = Fx::new();
    let task = fx.task("Fix the bug");
    run_git(&fx.repo, &["checkout", "-q", "-b", BRANCH]);
    commit_a_file(&fx.repo, "work.txt");
    run_git(&fx.repo, &["checkout", "-q", "main"]);

    fx.ws.delete_task_and_workspace(&task.id, false).unwrap();

    assert!(branch_exists(&fx, BRANCH));
}

#[test]
fn a_left_over_branch_whose_files_were_lost_gives_way_to_the_base() {
    let fx = Fx::new();
    run_git(&fx.repo, &["checkout", "-q", "-b", LEFT]);
    let work = commit_a_file(&fx.repo, "work.txt");
    run_git(&fx.repo, &["checkout", "-q", "main"]);
    run_git(&fx.repo, &["checkout", "-q", "-b", "dev"]);
    let dev = commit_a_file(&fx.repo, "dev.txt");
    run_git(&fx.repo, &["checkout", "-q", "main"]);
    lose_tree_of(&fx.repo, &work);
    set_pattern(&fx, "qa/{id}-{slug}");
    let task = fx.task("Fix the bug");

    let created = fx.ws.create(&task.id, Some("dev"), None).unwrap();

    assert_eq!(created.branch.as_deref(), Some(LEFT));
    assert_eq!(head(&created), dev);
}

// Row C: the named branch is only on origin, and its copy here lost its files.
#[test]
fn downloads_a_branch_only_on_origin_again_when_its_files_were_lost() {
    let fx = Fx::new();
    bare_origin(fx.root.path());
    run_git(&fx.repo, &["checkout", "-q", "-b", "scratch"]);
    let commit = commit_a_file(&fx.repo, "f.txt");
    run_git(
        &fx.repo,
        &["push", "--quiet", "origin", "scratch:refs/heads/feature-x"],
    );
    run_git(&fx.repo, &["fetch", "--quiet", "origin", "feature-x"]);
    run_git(&fx.repo, &["checkout", "-q", "main"]);
    run_git(&fx.repo, &["branch", "-q", "-D", "scratch"]);
    lose_tree_of(&fx.repo, &commit);
    let task = fx.task("Fix the bug");

    let created = fx.ws.create(&task.id, None, Some("feature-x")).unwrap();

    assert_eq!(created.branch.as_deref(), Some("feature-x"));
    assert_eq!(head(&created), commit);
    let log = fx.log_lines();
    let line = "T-0001 workspace: fetch 0 ms, repair 0 ms, checkout 0 ms, ok";
    assert!(log.contains(&line.to_string()), "{log:?}");
}

// A2: the add of a branch that was there fails in git itself (not in the start check); the
// branch and the folder that was there both stay.
#[test]
fn a_failed_checkout_of_a_branch_that_was_there_keeps_it() {
    let fx = Fx::new();
    run_git(&fx.repo, &["branch", "feature-x"]);
    let task = fx.task("Fix the bug");
    let path = fx.worktrees.join(&task.id);
    fs::create_dir_all(&path).unwrap();
    fs::write(path.join("mine.txt"), "mine\n").unwrap();

    let made = fx.ws.create(&task.id, None, Some("feature-x"));

    assert!(is_git(&made), "{made:?}");
    assert!(branch_exists(&fx, "feature-x"));
    assert!(path.join("mine.txt").exists());
}
