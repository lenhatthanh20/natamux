use super::*;
use crate::branches::{delete_branch_force, list_branches};
use crate::ci_snapshot::unpin_task;
use crate::exec::thread_spawn_count;
use crate::test_support::{bare_origin, run_git, test_repo};

fn spawns_of(work: impl FnOnce()) -> u64 {
    let before = thread_spawn_count();
    work();
    thread_spawn_count() - before
}

#[test]
fn origin_head_is_read_from_its_file() {
    let (root, repo) = test_repo();
    assert_eq!(origin_head_branch(&repo), Some(None));
    bare_origin(root.path());
    run_git(&repo, &["push", "origin", "main"]);
    run_git(&repo, &["remote", "set-head", "origin", "main"]);
    assert_eq!(origin_head_branch(&repo), Some(Some("main".to_string())));
}

#[test]
fn origin_head_of_an_odd_form_is_left_to_git() {
    let (_root, repo) = test_repo();
    let file = repo.join(".git/refs/remotes/origin/HEAD");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "0123456789012345678901234567890123456789\n").unwrap();
    assert_eq!(origin_head_branch(&repo), None);
}

#[test]
fn a_branch_list_needs_one_process_without_origin_head() {
    let (_root, repo) = test_repo();
    let mut list = None;
    let spawns = spawns_of(|| list = Some(list_branches(&repo).unwrap()));
    assert_eq!(spawns, 1);
    assert_eq!(list.unwrap().default_branch.as_deref(), Some("main"));
}

#[test]
fn a_ref_is_absent_only_when_neither_a_file_nor_packed_refs_has_it() {
    let (_root, repo) = test_repo();
    run_git(&repo, &["branch", "loose"]);
    run_git(&repo, &["branch", "packed"]);
    run_git(&repo, &["pack-refs", "--all", "--prune"]);
    run_git(&repo, &["branch", "fresh"]);
    assert!(!ref_is_absent(&repo, "refs/heads/loose"));
    assert!(!ref_is_absent(&repo, "refs/heads/packed"));
    assert!(!ref_is_absent(&repo, "refs/heads/fresh"));
    assert!(ref_is_absent(&repo, "refs/heads/nope"));
}

#[test]
fn deleting_a_branch_that_is_gone_starts_no_process() {
    let (_root, repo) = test_repo();
    run_git(&repo, &["branch", "work"]);
    run_git(&repo, &["pack-refs", "--all", "--prune"]);
    assert_eq!(spawns_of(|| assert!(delete_branch_force(&repo, "work"))), 1);
    assert_eq!(spawns_of(|| assert!(delete_branch_force(&repo, "work"))), 0);
    let list = list_branches(&repo).unwrap();
    assert!(!list.branches.contains(&"work".to_string()));
}

#[test]
fn a_detached_head_still_lists_branches() {
    let (_root, repo) = test_repo();
    run_git(&repo, &["checkout", "--detach"]);
    let list = list_branches(&repo).unwrap();
    assert_eq!(list.current, None);
    assert_eq!(list.default_branch.as_deref(), Some("main"));
}

#[test]
fn pins_are_removed_and_a_task_without_pins_needs_no_process() {
    let (_root, repo) = test_repo();
    assert_eq!(spawns_of(|| unpin_task(&repo, "T-0001").unwrap()), 0);
    run_git(&repo, &["update-ref", "refs/natamux/ci/T-0001/a", "HEAD"]);
    assert!(!no_refs_under(&repo, "refs/natamux/ci/T-0001/"));
    run_git(&repo, &["pack-refs", "--all"]);
    assert!(!no_refs_under(&repo, "refs/natamux/ci/T-0001/"));
    unpin_task(&repo, "T-0001").unwrap();
    let left = run_git(&repo, &["for-each-ref", "refs/natamux/ci/T-0001/"]);
    assert!(left.trim().is_empty());
}
