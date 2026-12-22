use super::*;
use crate::test_support::{run_git, test_repo};

fn commit(repo: &Path, name: &str, text: &str, message: &str) {
    std::fs::write(repo.join(name), text).unwrap();
    run_git(repo, &["add", name]);
    run_git(repo, &["commit", "-m", message]);
}

fn hash_of(repo: &Path, name: &str) -> String {
    let hash = git(repo, &["rev-parse", name], None, &[]).unwrap();
    hash.trim().to_string()
}

/// M493: the History view shows an older commit, not the last one.
#[test]
fn shows_what_an_older_commit_changed() {
    let (_root, repo) = test_repo();
    commit(&repo, "a.txt", "one\n", "Add a");
    commit(&repo, "b.txt", "two\n", "Add b");
    let shown = show_commit(&repo, &hash_of(&repo, "HEAD~1")).unwrap();
    assert!(!shown.truncated);
    assert!(shown.patch.contains("Add a"), "{}", shown.patch);
    assert!(shown.patch.contains("+one"), "{}", shown.patch);
    assert!(!shown.patch.contains("b.txt"), "{}", shown.patch);
}

#[test]
fn cuts_a_big_patch_at_a_whole_letter() {
    let (_root, repo) = test_repo();
    let limit = usize::try_from(MAX_FILE_BYTES).unwrap();
    let text = "\u{1ec7}\n".repeat(limit / 3);
    commit(&repo, "big.txt", &text, "Add big");
    let shown = show_commit(&repo, &hash_of(&repo, "HEAD")).unwrap();
    assert!(shown.truncated);
    assert!(shown.patch.len() <= limit);
}

#[test]
fn refuses_what_is_not_the_hash_of_a_commit() {
    let (_root, repo) = test_repo();
    for name in ["HEAD", "--output=x", "abc", "", "main~1"] {
        assert!(show_commit(&repo, name).is_err(), "{name}");
    }
    // A tree has a hash too.
    let tree = hash_of(&repo, "HEAD^{tree}");
    assert!(show_commit(&repo, &tree).is_err());
}
