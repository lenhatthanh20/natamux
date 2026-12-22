//! The Changes tab for the whole branch: committed and not committed work against the commit
//! where the branch left its base.

use natamux_git::exec::spawn_count;
use natamux_git::test_support::commit_a_file;
use natamux_proto::workspaces::changes::{ChangeScope, ImageSide};

use super::*;

const BRANCH_SCOPE: ChangeScope = ChangeScope::Branch;

fn folder_of(task: &Task) -> PathBuf {
    PathBuf::from(task.workspace.clone().unwrap())
}

fn branch_paths(fx: &Fx, task_id: &str) -> Vec<String> {
    let list = fx.ws.change_list(task_id, BRANCH_SCOPE, true).unwrap();
    list.entries
        .iter()
        .map(|entry| entry.path.clone())
        .collect()
}

#[test]
fn lists_committed_work_that_the_uncommitted_list_does_not_have() {
    let fx = Fx::new();
    let task = fx.with_workspace("Fix the bug");
    commit_a_file(&folder_of(&task), "done.txt");
    fs::write(folder_of(&task).join("notes.txt"), "hello\n").unwrap();
    // The default branch went on: not the work of the task.
    commit_a_file(&fx.repo, "later.txt");

    let uncommitted = fx.ws.changes(&task.id, true).unwrap();
    assert_eq!(uncommitted.len(), 1);
    assert_eq!(uncommitted[0].path, "notes.txt");
    assert_eq!(branch_paths(&fx, &task.id), ["done.txt", "notes.txt"]);
}

// The lists and the diffs of a task are kept: one scope must not answer for the other.
#[test]
fn keeps_the_diffs_of_the_two_scopes_apart() {
    let fx = Fx::new();
    commit_a_file(&fx.repo, "a.txt");
    let task = fx.with_workspace("Fix the bug");
    let workspace = folder_of(&task);
    fs::write(workspace.join("a.txt"), "committed\n").unwrap();
    run_git(&workspace, &["commit", "-am", "work"]);
    fs::write(workspace.join("a.txt"), "not committed\n").unwrap();
    fx.ws.touch(&task.id);

    let last = fx.ws.file_diff(&task.id, "a.txt").unwrap();
    let whole = fx.ws.file_diff_in(&task.id, BRANCH_SCOPE, "a.txt").unwrap();
    let again = fx.ws.file_diff(&task.id, "a.txt").unwrap();

    assert_eq!(last.original.as_deref(), Some("committed\n"));
    assert_eq!(whole.original.as_deref(), Some("a.txt\n"));
    assert_eq!(whole.modified.as_deref(), Some("not committed\n"));
    assert_eq!(again, last);

    let side = ImageSide::Original;
    let blame = fx.ws.blame(&task.id, BRANCH_SCOPE, "a.txt", side).unwrap();
    assert_eq!(blame.commits[0].summary, "a.txt");
}

#[test]
fn a_touch_forgets_the_kept_list_of_the_whole_branch() {
    let fx = Fx::exclusive();
    let task = fx.with_workspace("Fix the bug");
    commit_a_file(&folder_of(&task), "done.txt");
    let read = || fx.ws.change_list(&task.id, BRANCH_SCOPE, false).unwrap();
    fx.ws.touch(&task.id);
    let first = read();
    let before = spawn_count();
    assert!(Arc::ptr_eq(&first, &read()));
    assert_eq!(spawn_count() - before, 0);

    fs::write(folder_of(&task).join("notes.txt"), "hello\n").unwrap();
    fx.ws.touch(&task.id);
    assert_eq!(read().entries.len(), 2);
}

#[test]
fn compares_a_subtask_with_the_branch_of_its_parent() {
    let fx = Fx::new();
    let parent = fx.with_workspace("Parent");
    commit_a_file(&folder_of(&parent), "parent.txt");
    let part = fx.task_with(json!({ "title": "Part A", "parentId": parent.id }));
    let child = fx.ws.create(&part.id, None, None).unwrap();
    commit_a_file(&folder_of(&child), "child.txt");

    assert_eq!(branch_paths(&fx, &child.id), ["child.txt"]);
    assert_eq!(branch_paths(&fx, &parent.id), ["parent.txt"]);
}

#[test]
fn refuses_a_file_that_the_branch_did_not_change() {
    let fx = Fx::new();
    commit_a_file(&fx.repo, "same.txt");
    let task = fx.with_workspace("Fix the bug");
    for path in ["same.txt", "../repo/same.txt", "/etc/passwd"] {
        let read = fx.ws.file_diff_in(&task.id, BRANCH_SCOPE, path);
        assert!(is_not_changed(&read), "{path}");
    }
}

#[test]
fn says_that_a_branch_with_more_than_one_merge_base_cannot_be_compared() {
    let fx = Fx::new();
    let task = fx.with_workspace("Fix the bug");
    let ours = commit_a_file(&folder_of(&task), "ours.txt");
    let theirs = commit_a_file(&fx.repo, "theirs.txt");
    run_git(&fx.repo, &["merge", "--no-ff", "-m", "one", &ours]);
    run_git(
        &folder_of(&task),
        &["merge", "--no-ff", "-m", "two", &theirs],
    );

    let list = fx.ws.change_list(&task.id, BRANCH_SCOPE, true);
    let Err(error) = list else {
        panic!("the list was read");
    };
    let text = error.to_string();
    assert!(text.contains("more than one merge base"), "{text}");
    assert_eq!(error.status_and_code(), (409, "conflict"));
}
