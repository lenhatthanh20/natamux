//! Helpers for the tests of `natamux-git`, `natamux-stages` and `natamux-daemon` (feature
//! `test-support`): a temporary folder that goes away at the end, and git repositories.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test helpers fail the test"
)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new(label: &str) -> TempDir {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let path = std::env::temp_dir().join(format!(
            "natamux-git-{label}-{}-{nanos}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&path).unwrap();
        // macOS's temp folder is a link that git resolves; Windows' canonical form (`\\?\C:\…`)
        // is one git does not take.
        if cfg!(windows) {
            TempDir(path)
        } else {
            TempDir(path.canonicalize().unwrap())
        }
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn run_git(cwd: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(cwd)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?} failed");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// A real git repository with one empty commit on main. Returns the folder and the repository.
pub fn test_repo() -> (TempDir, PathBuf) {
    let root = TempDir::new("repo");
    let dir = root.path().join("repo");
    std::fs::create_dir(&dir).unwrap();
    run_git(&dir, &["init", "-b", "main"]);
    run_git(&dir, &["config", "user.name", "Test"]);
    run_git(&dir, &["config", "user.email", "test@example.com"]);
    run_git(&dir, &["config", "commit.gpgsign", "false"]);
    // Git for Windows turns LF into CRLF on checkout, and tests compare the bytes of files.
    run_git(&dir, &["config", "core.autocrlf", "false"]);
    run_git(&dir, &["commit", "--allow-empty", "-m", "init"]);
    (root, dir)
}

/// A bare repository next to the test repository (in `root`), added as its `origin`.
pub fn bare_origin(root: &Path) -> PathBuf {
    let remote = root.join("origin.git");
    let repo = root.join("repo");
    run_git(
        root,
        &["init", "--bare", "-b", "main", remote.to_str().unwrap()],
    );
    run_git(
        &repo,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    remote
}

/// Commits a file on the branch checked out in `repo`, so the commit has a tree of its own (git
/// always has the empty tree). Gives the commit.
pub fn commit_a_file(repo: &Path, name: &str) -> String {
    let path = repo.join(name);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, format!("{name}\n")).unwrap();
    run_git(repo, &["add", "--all"]);
    run_git(repo, &["commit", "-m", name]);
    run_git(repo, &["rev-parse", "HEAD"]).trim().to_string()
}

/// Deletes the root tree of `rev` from `repo`, as a lost pack does: the commit stays, its files
/// cannot be read. Gives the tree.
pub fn lose_tree_of(repo: &Path, rev: &str) -> String {
    lose_object(repo, &format!("{rev}^{{tree}}"))
}

/// Deletes the object `rev` names (such as `<commit>:dir`) from `repo`. It must be a loose
/// object, as the objects of a fresh commit are. Gives its id.
pub fn lose_object(repo: &Path, rev: &str) -> String {
    let id = run_git(repo, &["rev-parse", rev]).trim().to_string();
    let common = run_git(repo, &["rev-parse", "--git-common-dir"]);
    let objects = repo.join(common.trim()).join("objects");
    let file = objects.join(&id[..2]).join(&id[2..]);
    // Git writes objects read-only, and Windows does not delete a read-only file.
    let mut permissions = std::fs::metadata(&file).unwrap().permissions();
    #[allow(
        clippy::permissions_set_readonly_false,
        reason = "the file is deleted next"
    )]
    permissions.set_readonly(false);
    std::fs::set_permissions(&file, permissions).unwrap();
    std::fs::remove_file(file).unwrap();
    id
}
