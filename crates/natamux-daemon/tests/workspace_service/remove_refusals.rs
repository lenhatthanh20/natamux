//! `describe('remove')`, part 3: a task without a workspace, a path that is not a worktree, and
//! worktrees with changes.

use std::fs;

use natamux_daemon::terminals::screen_files::{save_screen, screens_dir};
use natamux_store::task_files::task_file_path;

use super::remove::path_of;
use super::*;

#[test]
fn refuses_a_task_that_has_no_workspace() {
    let fx = Fx::new();
    let task = fx.task("Fix the bug");

    assert!(is_conflict(&fx.ws.remove(&task.id, true)));
}

// Each one puts something at the path that is not a worktree of the repository.
fn refuses_a_path_that_is_not_a_worktree(make: impl Fn(&Fx, &Path)) {
    let fx = Fx::new();
    let task = fx.task("Fix the bug");
    let created = fx.ws.create(&task.id, None, None).unwrap();
    let path = path_of(&created);
    delete_folder(&fx, &path, true);
    make(&fx, &path);
    let before = contents_of(&path);

    let error = fx.ws.remove(&task.id, true).unwrap_err();
    let forced = fx.ws.remove_anyway(&task.id, true).unwrap_err();

    assert!(matches!(error, WorkspaceError::Conflict(_)));
    assert!(error.to_string().contains(path_text(&path)));
    assert!(error.to_string().contains("not a git worktree"));
    assert_eq!(forced.to_string(), error.to_string());
    assert!(fx.closed_ids().is_empty());
    assert_eq!(contents_of(&path), before);
    assert_eq!(fx.workspace_of(&task.id), created.workspace);
    assert!(
        !fx.event_kinds(&task.id)
            .contains(&"workspace.removed".to_string())
    );
    assert!(fx.branch_exists(BRANCH));
}

#[test]
fn refuses_a_path_that_is_a_folder_with_a_file_instead_of_a_worktree_and_leaves_it_alone() {
    refuses_a_path_that_is_not_a_worktree(|_, path| {
        fs::create_dir(path).unwrap();
        fs::write(path.join("notes.txt"), "my own files").unwrap();
    });
}

#[test]
fn refuses_a_path_that_is_an_empty_folder_instead_of_a_worktree_and_leaves_it_alone() {
    refuses_a_path_that_is_not_a_worktree(|_, path| fs::create_dir(path).unwrap());
}

#[test]
fn refuses_a_path_that_is_a_worktree_of_another_repository_instead_of_a_worktree_and_leaves_it_alone()
 {
    refuses_a_path_that_is_not_a_worktree(|fx, path| {
        let other = fx.root.path().join("other");
        run_git(fx.root.path(), &["init", "-b", "main", path_text(&other)]);
        run_git(&other, &["commit", "--allow-empty", "-m", "other"]);
        run_git(&other, &["worktree", "add", path_text(path)]);
    });
}

#[test]
fn refuses_a_path_that_is_a_git_repository_of_its_own_instead_of_a_worktree_and_leaves_it_alone() {
    refuses_a_path_that_is_not_a_worktree(|fx, path| {
        run_git(fx.root.path(), &["init", path_text(path)]);
    });
}

#[test]
fn refuses_a_path_that_is_a_file_instead_of_a_worktree_and_leaves_it_alone() {
    refuses_a_path_that_is_not_a_worktree(|_, path| fs::write(path, "not a folder").unwrap());
}

// Commits a file in the worktree, so that a change to it is a change to a tracked file.
fn commit_tracked_file(path: &Path) {
    fs::write(path.join("tracked.txt"), "first").unwrap();
    run_git(path, &["add", "tracked.txt"]);
    run_git(path, &["commit", "-m", "tracked"]);
}

fn edit_and_add_file(path: &Path) {
    fs::write(path.join("tracked.txt"), "edited").unwrap();
    fs::write(path.join("new.txt"), "new").unwrap();
}

fn stage_file(path: &Path) {
    fs::write(path.join("staged.txt"), "staged").unwrap();
    run_git(path, &["add", "staged.txt"]);
}

fn refuses_a_worktree_with_changes(delete_branch: bool, change: fn(&Path)) {
    let fx = Fx::new();
    let task = fx.task("Fix the bug");
    let path = path_of(&fx.ws.create(&task.id, None, None).unwrap());
    commit_tracked_file(&path);
    change(&path);
    let status = run_git(&path, &["status", "--porcelain"]);

    assert!(is_conflict(&fx.ws.remove(&task.id, delete_branch)));

    assert_eq!(run_git(&path, &["status", "--porcelain"]), status);
    assert!(fx.closed_ids().is_empty());
    let now = fx.tasks.get_task(&task.id).unwrap();
    assert_eq!(now.workspace, Some(path_text(&path).to_string()));
    assert_eq!(now.branch.as_deref(), Some(BRANCH));
    assert!(
        !fx.event_kinds(&task.id)
            .contains(&"workspace.removed".to_string())
    );
    assert!(fx.branch_exists(BRANCH));
}

#[test]
fn refuses_a_worktree_with_a_tracked_edit_and_a_new_file_delete_branch_false_and_leaves_it_as_it_was()
 {
    refuses_a_worktree_with_changes(false, edit_and_add_file);
}

#[test]
fn refuses_a_worktree_with_a_tracked_edit_and_a_new_file_delete_branch_true_and_leaves_it_as_it_was()
 {
    refuses_a_worktree_with_changes(true, edit_and_add_file);
}

#[test]
fn refuses_a_worktree_with_a_staged_change_only_delete_branch_false_and_leaves_it_as_it_was() {
    refuses_a_worktree_with_changes(false, stage_file);
}

fn removes_a_worktree_with_changes_anyway(change: fn(&Path)) {
    let fx = Fx::new();
    let task = fx.task("Fix the bug");
    let path = path_of(&fx.ws.create(&task.id, None, None).unwrap());
    commit_tracked_file(&path);
    change(&path);

    let result = fx.ws.remove_anyway(&task.id, true).unwrap();

    assert!(!path.exists());
    assert_eq!(result.task.workspace, None);
    assert_eq!(fx.closed_ids(), std::slice::from_ref(&task.id));
    // The commit is not merged, so the branch stays with it.
    assert!(!result.branch_deleted);
    assert_eq!(result.task.branch.as_deref(), Some(BRANCH));
    assert!(fx.branch_exists(BRANCH));
}

#[test]
fn removes_a_worktree_with_a_tracked_edit_and_a_new_file_anyway_and_keeps_the_unmerged_branch() {
    removes_a_worktree_with_changes_anyway(edit_and_add_file);
}

#[test]
fn removes_a_worktree_with_a_staged_change_anyway_and_keeps_the_unmerged_branch() {
    removes_a_worktree_with_changes_anyway(stage_file);
}

#[test]
fn removes_the_worktree_and_the_branch_of_a_deleted_task_with_changes_only_when_discarding() {
    let fx = Fx::new();
    let task = fx.task("Fix the bug");
    let path = path_of(&fx.ws.create(&task.id, None, None).unwrap());
    edit_and_add_file(&path);

    assert!(is_conflict(&fx.ws.remove_for_delete(&task.id, false)));
    assert!(path.join("new.txt").exists());

    let result = fx.ws.remove_for_delete(&task.id, true).unwrap();

    assert!(result.branch_deleted);
    assert!(!path.exists());
    assert!(!fx.branch_exists(BRANCH));
}

#[test]
fn a_refused_delete_keeps_every_file_of_the_task() {
    let fx = Fx::new();
    let task = fx.task("Fix the bug");
    let path = path_of(&fx.ws.create(&task.id, None, None).unwrap());
    edit_and_add_file(&path);
    save_screen(&fx.data, &task.id, "1", b"screen").unwrap();
    let screen = screens_dir(&fx.data, &task.id).join("1.ans");

    assert!(is_conflict(&fx.ws.remove_for_delete(&task.id, false)));

    assert!(task_file_path(&fx.data, &task.id).is_file());
    assert!(screen.is_file());
    assert!(path.join("new.txt").exists());
    assert!(fx.tasks.get_task(&task.id).is_ok());
}

/// T-0441: the worktree was checked for changes only before the terminals were closed, and the
/// trash takes the folder with no check: a file the agent wrote in between was deleted.
#[test]
fn refuses_a_file_the_agent_wrote_after_the_first_check() {
    let fx = Fx::new();
    let task = fx.task("Fix the bug");
    let created = fx.ws.create(&task.id, None, None).unwrap();
    let late = path_of(&created).join("late.txt");
    let written = late.clone();
    let ending = fx.build(|options| {
        options.close_terminals = Arc::new(move |_| fs::write(&written, "work").unwrap());
    });

    assert!(is_conflict(&ending.remove(&task.id, false)));

    assert_eq!(fs::read_to_string(&late).unwrap(), "work");
    assert_eq!(fx.workspace_of(&task.id), created.workspace);
}
