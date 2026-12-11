//! Go to File: the 200,000 cap and the list kept per worktree (B-E6).

use std::fs;

use natamux_daemon::workspaces::changes::MAX_FILE_NAMES;
use natamux_daemon::workspaces::kept_files::{FILE_LIST_MAX_AGE_MS, list_key};
use natamux_git::exec::spawn_count;

use super::*;

fn task_with_workspace(fx: &Fx) -> (Task, PathBuf) {
    let task = fx.with_workspace("Fix the bug");
    let workspace = PathBuf::from(task.workspace.clone().unwrap());
    (task, workspace)
}

fn has(list: &natamux_proto::workspaces::files::FileList, name: &str) -> bool {
    list.files.iter().any(|file| file == name)
}

#[test]
fn sees_up_to_200000_files() {
    assert_eq!(MAX_FILE_NAMES, 200_000);
}

#[test]
fn keeps_the_list_while_the_index_and_head_stay() {
    let fx = Fx::exclusive();
    let (task, workspace) = task_with_workspace(&fx);
    let first = fx.ws.file_names(&task.id).unwrap();

    let before = spawn_count();
    let again = fx.ws.file_names(&task.id).unwrap();
    assert_eq!(spawn_count() - before, 0);
    assert!(Arc::ptr_eq(&first, &again));

    // A new file alone moves neither key: the kept list is still used.
    fs::write(workspace.join("new.txt"), "new\n").unwrap();
    assert!(!has(&fx.ws.file_names(&task.id).unwrap(), "new.txt"));
}

#[test]
fn reads_the_list_again_after_a_touch() {
    let fx = Fx::new();
    let (task, workspace) = task_with_workspace(&fx);
    fx.ws.file_names(&task.id).unwrap();
    fs::write(workspace.join("new.txt"), "new\n").unwrap();
    // As a hook or shell of the task does after a change.
    fx.ws.touch(&task.id);

    assert!(has(&fx.ws.file_names(&task.id).unwrap(), "new.txt"));
}

#[test]
fn reads_the_list_again_when_the_index_or_head_moved() {
    let fx = Fx::new();
    let (task, workspace) = task_with_workspace(&fx);
    fx.ws.file_names(&task.id).unwrap();
    let key = list_key(&workspace).unwrap();

    fs::write(workspace.join("staged.txt"), "staged\n").unwrap();
    run_git(&workspace, &["add", "staged.txt"]);
    assert_ne!(list_key(&workspace).unwrap(), key);
    assert!(has(&fx.ws.file_names(&task.id).unwrap(), "staged.txt"));

    let staged = list_key(&workspace).unwrap();
    fs::write(workspace.join("later.txt"), "later\n").unwrap();
    run_git(&workspace, &["commit", "-qm", "staged"]);
    assert_ne!(list_key(&workspace).unwrap(), staged);
    // The commit moved the branch: the list is read again and sees the new file.
    assert!(has(&fx.ws.file_names(&task.id).unwrap(), "later.txt"));
}

#[test]
fn reads_the_list_again_once_it_is_old_for_a_file_made_outside_natamux() {
    let fx = Fx::new();
    let (task, workspace) = task_with_workspace(&fx);
    fx.ws.file_names(&task.id).unwrap();
    // No touch, no index or HEAD change: only the age brings it in.
    fs::write(workspace.join("outside.txt"), "outside\n").unwrap();
    fx.move_clock(FILE_LIST_MAX_AGE_MS - 1);
    assert!(!has(&fx.ws.file_names(&task.id).unwrap(), "outside.txt"));

    fx.move_clock(1);
    assert!(has(&fx.ws.file_names(&task.id).unwrap(), "outside.txt"));
}
