use super::*;

#[test]
fn a_failed_add_deletes_only_a_branch_it_made() {
    let failed = GitError("git worktree failed: fatal: unable to read tree (abc)".to_string());
    let taken = GitError("git worktree failed: fatal: a branch named 'x' already exists".into());

    assert!(made_the_branch(false, &failed));
    assert!(!made_the_branch(true, &failed));
    // Another create made the branch between the check and the add.
    assert!(!made_the_branch(false, &taken));
}
