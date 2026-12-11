use super::*;
use crate::test_support::test_repo;

#[test]
fn a_repository_is_claimed_once_until_the_claim_is_dropped() {
    let (_root, dir) = test_repo();
    let first = claim(&dir);
    assert!(first.is_some());
    assert!(claim(&dir).is_none());
    drop(first);
    assert!(claim(&dir).is_some());
}

#[test]
fn writes_the_commit_graph_file() {
    let (_root, dir) = test_repo();
    write_now(&dir);
    assert!(dir.join(".git/objects/info/commit-graph").exists());
}

#[test]
fn a_failed_write_is_not_an_error() {
    let root = crate::test_support::TempDir::new("no-repo");
    write_now(root.path());
}
