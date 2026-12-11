//! The delete of a worktree folder in one rename. The folder moves into `.natamux-trash` next to
//! the other worktrees, which is the same volume, so the move is at once whatever the file count.
//! Git's entry of that one worktree is dropped, and a thread deletes the folder after. What a stop
//! leaves, entry and folder, is deleted at the next start.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use natamux_git::exec::GitError;
use natamux_git::worktrees::remove_worktree;
use natamux_proto::tasks::task::Task;

use crate::workspaces::service::WorkspaceService;

/// The folder inside a worktrees folder that holds the folders waiting to be deleted. The name is
/// Natamux's own, so a user's `.trash` there is never touched.
pub const TRASH: &str = ".natamux-trash";

static COUNT: AtomicU32 = AtomicU32::new(0);

/// Moves `folder` into the trash of its parent folder, as `<name>-<pid>-<n>`. A link or a file is
/// refused, so only a real folder moves.
pub fn move_to_trash(folder: &Path) -> io::Result<PathBuf> {
    if !fs::symlink_metadata(folder)?.is_dir() {
        return Err(io::Error::other("not a folder"));
    }
    let (Some(parent), Some(name)) = (folder.parent(), folder.file_name()) else {
        return Err(io::Error::other("no parent folder"));
    };
    let trash = parent.join(TRASH);
    fs::create_dir_all(&trash)?;
    let count = COUNT.fetch_add(1, Ordering::SeqCst);
    let target = trash.join(format!(
        "{}-{}-{count}",
        name.to_string_lossy(),
        std::process::id()
    ));
    fs::rename(folder, &target)?;
    Ok(target)
}

/// The worktree folder name of a trash entry `<name>-<pid>-<n>`; `None` for an entry that
/// `move_to_trash` did not make.
fn original_name(entry: &str) -> Option<&str> {
    let mut parts = entry.rsplitn(3, '-');
    let (count, pid, name) = (parts.next()?, parts.next()?, parts.next()?);
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    (digits(count) && digits(pid) && !name.is_empty()).then_some(name)
}

/// Git's folder for one worktree (`<common dir>/worktrees/<id>`), read from the worktree's `.git`
/// file. A relative path there is relative to `base`, the worktree folder.
fn admin_dir(dot_git: &Path, base: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(dot_git).ok()?;
    let line = text.lines().next()?.strip_prefix("gitdir:")?.trim();
    let admin = base.join(line);
    (admin.parent()?.file_name()? == "worktrees").then_some(admin)
}

// A live worktree's `.git` file points back at this folder; git reuses an id once it is free.
fn in_use(admin: &Path) -> bool {
    let Ok(text) = fs::read_to_string(admin.join("gitdir")) else {
        return false;
    };
    let dot_git = admin.join(text.trim());
    let Some(base) = dot_git.parent() else {
        return false;
    };
    match (admin_dir(&dot_git, base), admin.canonicalize()) {
        (Some(target), Ok(admin)) => target.canonicalize().is_ok_and(|target| target == admin),
        _ => false,
    }
}

/// Drops git's entry of one worktree whose folder is gone, as `git worktree prune` does for that
/// entry only: a user's other stale worktrees (say on a drive not mounted) stay. A locked entry
/// stays too. True when the entry is gone.
fn forget_admin(admin: &Path) -> bool {
    if !admin.exists() {
        return true;
    }
    if admin.join("locked").exists() || in_use(admin) {
        return false;
    }
    fs::remove_dir_all(admin).is_ok()
}

// Links are removed, never followed.
fn delete_entry(path: &Path) -> io::Result<()> {
    if fs::symlink_metadata(path)?.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

/// Deletes what `move_to_trash` left in the trash of `worktrees_dir`, and git's entry of each
/// folder when a stop came before it was dropped. Other entries stay. A failure is logged and the
/// rest goes on.
pub fn empty_trash_in(worktrees_dir: &Path, log: &dyn Fn(&str)) {
    let Ok(entries) = fs::read_dir(worktrees_dir.join(TRASH)) else {
        return;
    };
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str().and_then(original_name) else {
            continue;
        };
        let path = entry.path();
        if let Some(admin) = admin_dir(&path.join(".git"), &worktrees_dir.join(name)) {
            forget_admin(&admin);
        }
        if let Err(error) = delete_entry(&path) {
            log(&format!(
                "Could not delete {} from the trash: {error}",
                path.display()
            ));
        }
    }
}

impl WorkspaceService {
    /// Deletes the folders that a stop left in the trash, on a thread of its own: the start does
    /// not wait for it.
    pub fn empty_trash(&self) {
        let mut dirs = vec![self.worktrees_dir.clone()];
        for repo in self.repos.list().unwrap_or_default() {
            dirs.extend(repo.worktrees_dir.map(PathBuf::from));
        }
        dirs.sort();
        dirs.dedup();
        let log = Arc::clone(&self.log);
        self.background(move || {
            for dir in dirs {
                empty_trash_in(&dir, &*log);
            }
        });
    }

    /// Takes the worktree away: into the trash with one rename, git's entry of this worktree
    /// dropped, and a thread that deletes the folder. Where that cannot be done, it is
    /// `git worktree remove`.
    pub(crate) fn drop_worktree(
        &self,
        task: &Task,
        repo_dir: &Path,
        folder: &Path,
        force: bool,
    ) -> Result<(), GitError> {
        if self.is_in_worktrees_dir(task, folder)
            && let Some(admin) = admin_dir(&folder.join(".git"), folder)
            && let Ok(moved) = move_to_trash(folder)
        {
            if forget_admin(&admin) {
                let log = Arc::clone(&self.log);
                self.background(move || {
                    if let Err(error) = delete_entry(&moved) {
                        log(&format!(
                            "Could not delete {} from the trash: {error}",
                            moved.display()
                        ));
                    }
                });
                return Ok(());
            }
            // Git still lists it (a locked worktree): the folder goes back, and `remove` says why
            // it refuses.
            if let Err(error) = fs::rename(&moved, folder) {
                return Err(GitError(format!(
                    "Could not put {} back after git kept its entry: {error}",
                    folder.display()
                )));
            }
        }
        remove_worktree(repo_dir, folder, force)
    }

    // The trash is made only next to Natamux's own worktrees, never beside a folder that is
    // somewhere else.
    fn is_in_worktrees_dir(&self, task: &Task, folder: &Path) -> bool {
        let dir = self
            .repos
            .worktrees_dir_of(task.repo.as_deref())
            .unwrap_or_else(|| self.worktrees_dir.clone());
        let parent = folder
            .parent()
            .and_then(|parent| parent.canonicalize().ok());
        parent.is_some() && parent == dir.canonicalize().ok()
    }
}
