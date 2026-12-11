//! B-W1: a worktree is deleted by one rename into `.natamux-trash`, then by a thread. A failed
//! rename falls back to `git worktree remove`.

use std::fs;

use natamux_daemon::workspaces::trash::{TRASH, move_to_trash};
use natamux_git::worktrees::{WorktreeState, worktree_state};

use super::*;

fn trash_names(fx: &Fx) -> Vec<String> {
    match fs::read_dir(fx.worktrees.join(TRASH)) {
        Ok(entries) => entries
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect(),
        Err(_) => Vec::new(),
    }
}

#[test]
fn the_folder_is_gone_and_git_forgets_it_before_the_trash_is_emptied() {
    let fx = Fx::new();
    let task = fx.task("Fix the bug");
    let created = fx.ws.create(&task.id, None, None).unwrap();
    let folder = PathBuf::from(created.workspace.unwrap());

    let result = fx.ws.remove(&task.id, true).unwrap();

    assert_eq!(result.task.workspace, None);
    assert!(!folder.exists());
    assert_eq!(
        worktree_state(&fx.repo, &folder).unwrap(),
        WorktreeState::Missing
    );
    fx.ws.settle();
    assert_eq!(trash_names(&fx), Vec::<String>::new());
}

#[test]
fn the_trash_a_stop_left_is_deleted_at_the_next_start() {
    let fx = Fx::new();
    let left = fx.worktrees.join(TRASH).join("T-0009-1-0");
    fs::create_dir_all(left.join("src")).unwrap();
    fs::write(left.join("src/a.rs"), "fn a() {}").unwrap();

    fx.ws.empty_trash();
    fx.ws.settle();

    assert!(!left.exists());
}

#[test]
fn a_trash_that_cannot_be_made_falls_back_to_git_remove() {
    let fx = Fx::new();
    let task = fx.task("Fix the bug");
    let created = fx.ws.create(&task.id, None, None).unwrap();
    let folder = PathBuf::from(created.workspace.unwrap());
    // A file where the folder should be, so the rename cannot be made.
    fs::write(fx.worktrees.join(TRASH), "in the way").unwrap();

    let result = fx.ws.remove(&task.id, true).unwrap();

    assert_eq!(result.task.workspace, None);
    assert!(!folder.exists());
    assert_eq!(
        worktree_state(&fx.repo, &folder).unwrap(),
        WorktreeState::Missing
    );
}

#[test]
fn the_start_deletes_only_what_natamux_put_in_its_trash() {
    let fx = Fx::new();
    let own = fx.worktrees.join(".trash").join("keep");
    fs::create_dir_all(&own).unwrap();
    let other = fx.worktrees.join(TRASH).join("notes");
    fs::create_dir_all(&other).unwrap();
    let left = fx.worktrees.join(TRASH).join("T-0009-1-0");
    fs::create_dir_all(&left).unwrap();

    fx.ws.empty_trash();
    fx.ws.settle();

    assert!(own.exists());
    assert!(other.exists());
    assert!(!left.exists());
}

#[test]
fn a_stop_after_the_rename_leaves_no_worktree_entry_after_the_next_start() {
    let fx = Fx::new();
    let task = fx.task("Fix the bug");
    let created = fx.ws.create(&task.id, None, None).unwrap();
    let folder = PathBuf::from(created.workspace.unwrap());
    // The rename alone, as when the daemon stops before git's entry is dropped.
    move_to_trash(&folder).unwrap();
    assert_eq!(
        worktree_state(&fx.repo, &folder).unwrap(),
        WorktreeState::Stale
    );

    fx.ws.empty_trash();
    fx.ws.settle();

    assert_eq!(
        worktree_state(&fx.repo, &folder).unwrap(),
        WorktreeState::Missing
    );
    assert_eq!(trash_names(&fx), Vec::<String>::new());
}

#[test]
fn a_delete_keeps_the_stale_worktrees_of_the_user() {
    let fx = Fx::new();
    let task = fx.task("Fix the bug");
    fx.ws.create(&task.id, None, None).unwrap();
    let mine = fx.root.path().join("mine");
    run_git(
        &fx.repo,
        &["worktree", "add", "-b", "mine", mine.to_str().unwrap()],
    );
    // A worktree on a drive that is not mounted now.
    fs::remove_dir_all(&mine).unwrap();

    fx.ws.remove(&task.id, true).unwrap();

    assert_eq!(
        worktree_state(&fx.repo, &mine).unwrap(),
        WorktreeState::Stale
    );
}
