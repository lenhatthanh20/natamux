//! Ports `packages/daemon/src/git/exec.ts`: the `git` helper, `GitError`, `withGitConfig`,
//! and the error text of a git that is missing.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use natamux_core::js::js_trim;
use natamux_core::privacy::redact::redact_text;
use natamux_core::security::{Egress, network_for};

use crate::process::{CapturedBytes, capture_bytes, text_of};

/// `MAX_OUTPUT_BYTES` of `git/exec.ts`.
pub const MAX_OUTPUT_BYTES: usize = 10 * 1024 * 1024;

/// `GITHUB_CREDENTIALS`: when git asks for a password for github.com, it asks the GitHub CLI.
pub const GITHUB_CREDENTIALS: [(&str, &str); 1] = [(
    "credential.https://github.com.helper",
    "!gh auth git-credential",
)];

/// `GitError`: `git <command> failed: <detail>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitError(pub String);

impl std::fmt::Display for GitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for GitError {}

/// A branch or ref name that is safe as a git argument: git reads a name that starts with `-`
/// as an option (`--upload-pack=...` runs a command), so it is refused, as is an empty name.
pub fn checked_ref(name: &str) -> Result<&str, GitError> {
    if name.is_empty() || name.starts_with('-') {
        return Err(GitError(format!("git ref refused: {name:?}")));
    }
    Ok(name)
}

pub use natamux_core::child_env::with_git_config;

static SPAWNS: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
thread_local! {
    // Tests run in parallel in one process, so a test reads the spawns of its own thread.
    static THREAD_SPAWNS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How many git and gh processes this daemon started, for the benchmark. Not shown to users.
pub fn spawn_count() -> u64 {
    SPAWNS.load(Ordering::Relaxed)
}

/// Counts one spawn. Every git and gh call makes it before it starts the process, so a process
/// that cannot start is counted too.
pub fn note_spawn() {
    SPAWNS.fetch_add(1, Ordering::Relaxed);
    #[cfg(test)]
    THREAD_SPAWNS.with(|count| count.set(count.get() + 1));
}

#[cfg(test)]
pub(crate) fn thread_spawn_count() -> u64 {
    THREAD_SPAWNS.with(std::cell::Cell::get)
}

/// `OutsideWorkspaceError`: a link that leaves the workspace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutsideWorkspaceError(pub String);

impl std::fmt::Display for OutsideWorkspaceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} points outside the workspace, so it is not shown",
            self.0
        )
    }
}

impl std::error::Error for OutsideWorkspaceError {}

fn run(
    cwd: &Path,
    args: &[&str],
    timeout: Option<Duration>,
    env: &[(String, String)],
) -> Result<Vec<u8>, GitError> {
    run_checked(cwd, args, timeout, env, false)
}

/// `pinned`: a remote call whose URL `crate::egress` resolved and checked, the only kind that
/// passes the allowlist backstop.
pub(crate) fn run_checked(
    cwd: &Path,
    args: &[&str],
    timeout: Option<Duration>,
    env: &[(String, String)],
    pinned: bool,
) -> Result<Vec<u8>, GitError> {
    if let Some(refused) = crate::offline::backstop(cwd, args, pinned) {
        return Err(refused);
    }
    let command = git_command(cwd, args, env);
    note_spawn();
    let ran = capture_bytes(
        command,
        timeout.unwrap_or(Duration::from_secs(60 * 60 * 24 * 365)),
        MAX_OUTPUT_BYTES,
    );
    if ran.code == Some(0) && !ran.overflow {
        return Ok(ran.stdout);
    }
    // Git's stderr and the arguments can hold a remote URL with a token in it.
    Err(GitError(redact_text(&format!(
        "git {} failed: {}",
        args.first().unwrap_or(&""),
        error_text(&ran, args)
    ))))
}

/// The git process of `run_checked` and `git_stream_records`, with no pipes set yet.
fn git_command(cwd: &Path, args: &[&str], env: &[(String, String)]) -> Command {
    let env = call_env(cwd, env);
    let mut command = Command::new("git");
    command
        .env("GIT_TERMINAL_PROMPT", "0")
        // The code reads git's messages ("no such path", "already exists"): they must stay
        // English whatever the user's language is. Not LC_ALL: hooks keep the user's encoding.
        .env("LANGUAGE", "C")
        .envs(env.iter().map(|(key, value)| (key, value)));
    // After the caller's variables: the pinned git folders of an isolated worktree must win.
    natamux_core::security::harden_git_in(&mut command, cwd, &env);
    command.args(args).current_dir(cwd);
    natamux_core::login_path::apply(&mut command);
    command
}

/// Runs git and gives each NUL-ended record of its stdout to `on_record` as it comes, with no
/// cap: a file list of a large repository passes the 10 MB of `MAX_OUTPUT_BYTES`. The stderr
/// keeps that cap. A git that fails, or a stdout that ends inside a record, is an error, never a
/// short list.
pub fn git_stream_records(
    cwd: &Path,
    args: &[&str],
    on_record: &mut dyn FnMut(&[u8]),
) -> Result<(), GitError> {
    // Git's stderr and the arguments can hold a remote URL with a token in it.
    let fail = |detail: &str| {
        let name = args.first().unwrap_or(&"");
        GitError(redact_text(&format!("git {name} failed: {detail}")))
    };
    if let Some(refused) = crate::offline::backstop(cwd, args, false) {
        return Err(refused);
    }
    let mut command = git_command(cwd, args, &[]);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    note_spawn();
    let mut child = command.spawn().map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            fail("git is not installed or not on the PATH")
        } else {
            fail(&error.to_string())
        }
    })?;
    let stderr = child
        .stderr
        .take()
        .map(|pipe| std::thread::spawn(move || read_capped(pipe)));
    let read = match child.stdout.take() {
        Some(pipe) => read_records(pipe, on_record),
        None => Err(std::io::Error::other("no pipe to git")),
    };
    if read.is_err() {
        let _ = child.kill();
    }
    let status = child.wait();
    let stderr = stderr
        .and_then(|reader| reader.join().ok())
        .unwrap_or_default();
    let ok = status.is_ok_and(|done| done.success());
    match read {
        Ok(()) if ok => Ok(()),
        _ if !js_trim(&stderr).is_empty() => Err(fail(js_trim(&stderr))),
        Err(error) => Err(fail(&error.to_string())),
        Ok(()) => Err(fail(&format!("Command failed: git {}", args.join(" ")))),
    }
}

/// Gives each record of `pipe` that ends with a NUL byte to `on_record`, without the NUL; empty
/// records are left out. Bytes after the last NUL mean the stream was cut: an error.
pub fn read_records(pipe: impl Read, on_record: &mut dyn FnMut(&[u8])) -> std::io::Result<()> {
    let mut reader = BufReader::with_capacity(64 * 1024, pipe);
    let mut record = Vec::new();
    loop {
        record.clear();
        if reader.read_until(0, &mut record)? == 0 {
            return Ok(());
        }
        if record.pop() != Some(0) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "the output of git ended inside a record",
            ));
        }
        if !record.is_empty() {
            on_record(&record);
        }
    }
}

/// The stderr up to `MAX_OUTPUT_BYTES`; the rest is read and dropped, so git never blocks on it.
fn read_capped(mut pipe: impl Read) -> String {
    let mut text = Vec::new();
    let _ = pipe
        .by_ref()
        .take(MAX_OUTPUT_BYTES as u64)
        .read_to_end(&mut text);
    let _ = std::io::copy(&mut pipe, &mut std::io::sink());
    text_of(text)
}

/// `env`, and no lazy fetch of a partial clone and no LFS download while the network is closed:
/// both reach a remote from commands the backstop does not know.
pub(crate) fn call_env(cwd: &Path, env: &[(String, String)]) -> Vec<(String, String)> {
    let mut env = env.to_vec();
    if lazy_fetch_blocked(cwd) {
        for key in ["GIT_NO_LAZY_FETCH", "GIT_LFS_SKIP_SMUDGE"] {
            env.push((key.to_string(), "1".to_string()));
        }
    }
    env
}

/// True when git in `cwd` may not fetch the missing objects of a partial clone by itself.
pub fn lazy_fetch_blocked(cwd: &Path) -> bool {
    natamux_core::offline::offline() || network_for(cwd).egress != Egress::Open
}

/// The variables of a program that runs git in `cwd` by itself (gh): while the hardening is on,
/// that git gets the pinned git folders of an isolated worktree, no hook, no fsmonitor and no
/// system config.
pub fn tool_git_env(cwd: &Path) -> Vec<(String, String)> {
    let config = natamux_core::security::hardening_config();
    if config.is_empty() {
        return Vec::new();
    }
    let entries: Vec<(&str, &str)> = config
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    let count = std::env::var("GIT_CONFIG_COUNT").ok();
    let mut env = with_git_config(count.as_deref(), &entries);
    env.push(("GIT_CONFIG_NOSYSTEM".to_string(), "1".to_string()));
    env.extend(natamux_core::security::git_pins(cwd));
    env
}

/// `errorText`: why a git call failed, as Node words it.
fn error_text(ran: &CapturedBytes, args: &[&str]) -> String {
    if ran.not_found {
        return "git is not installed or not on the PATH".into();
    }
    let stderr = js_trim(&ran.stderr);
    if !stderr.is_empty() {
        return stderr.to_string();
    }
    if ran.overflow {
        return "stdout maxBuffer length exceeded".into();
    }
    // The message of Node's `execFile` error: the command, a line break, and the stderr.
    format!("Command failed: git {}\n{}", args.join(" "), ran.stderr)
}

/// Runs git with an argument list, never a shell. `timeout` None waits for the end.
pub fn git(
    cwd: &Path,
    args: &[&str],
    timeout: Option<Duration>,
    env: &[(String, String)],
) -> Result<String, GitError> {
    run(cwd, args, timeout, env).map(text_of)
}

/// `gitBuffer`: the stdout of git as bytes, for a file that may not be text.
pub fn git_bytes(cwd: &Path, args: &[&str]) -> Result<Vec<u8>, GitError> {
    run(cwd, args, None, &[])
}

/// An object of git read with its size known first.
#[derive(Debug, PartialEq, Eq)]
pub enum BlobRead {
    Content(Vec<u8>),
    /// Bigger than the limit: the content was not read.
    TooLarge,
}

/// The object `spec` (for example `HEAD:src/a.rs`) with one `git cat-file --batch` process: it
/// reads the header first and kills git when the size is over `max`, so a large file is never
/// piped. A missing object fails as `cat-file -s` did.
pub fn git_blob_limited(worktree: &Path, spec: &str, max: u64) -> Result<BlobRead, GitError> {
    let fail = |detail: String| GitError(format!("git cat-file failed: {detail}"));
    // The batch input is one spec per line.
    if spec.contains('\n') {
        return Err(fail(format!("Not a valid object name {spec}")));
    }
    let mut command = blob_command(worktree);
    note_spawn();
    let mut child = command.spawn().map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            GitError("git cat-file failed: git is not installed or not on the PATH".into())
        } else {
            fail(error.to_string())
        }
    })?;
    let read = read_blob(&mut child, spec, max).map_err(|error| fail(error.to_string()));
    // The child may still run when the blob is too large or on an error.
    let _ = child.kill();
    let _ = child.wait();
    match read? {
        Some(read) => Ok(read),
        None => Err(fail(format!("Not a valid object name {spec}"))),
    }
}

/// The `git cat-file --batch` of `git_blob_limited`. A base blob that a partial clone lacks
/// would otherwise be fetched from the remote while the network is closed.
fn blob_command(worktree: &Path) -> Command {
    let mut command = Command::new("git");
    natamux_core::security::harden_git_at(&mut command, worktree);
    command
        .args(["cat-file", "--batch"])
        .current_dir(worktree)
        .env("GIT_TERMINAL_PROMPT", "0")
        .envs(call_env(worktree, &[]))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    natamux_core::login_path::apply(&mut command);
    command
}

// None: git says the object is missing.
fn read_blob(child: &mut Child, spec: &str, max: u64) -> std::io::Result<Option<BlobRead>> {
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(std::io::Error::other("no pipe to git"));
    };
    stdin.write_all(spec.as_bytes())?;
    stdin.write_all(b"\n")?;
    stdin.flush()?;
    let mut stdout = BufReader::new(stdout);
    let mut header = String::new();
    stdout.read_line(&mut header)?;
    let header = header.trim_end();
    if header.is_empty() || header.ends_with(" missing") || header.ends_with(" ambiguous") {
        return Ok(None);
    }
    // `<oid> <type> <size>`; a size that is not a number is never "too large", as before.
    let size: u64 = header
        .rsplit(' ')
        .next()
        .and_then(|size| size.parse().ok())
        .unwrap_or(0);
    if size > max {
        return Ok(Some(BlobRead::TooLarge));
    }
    let mut content = Vec::new();
    stdout.take(size).read_to_end(&mut content)?;
    Ok(Some(BlobRead::Content(content)))
}

/// The git folder of a checkout or linked worktree, and the folder its worktrees share. None
/// when `worktree` has no `.git` of its own (a subfolder) or it is not one this knows. In an
/// isolated worktree, its subfolders too, the pinned folders: the `.git` file is the agent's.
pub fn git_dirs(worktree: &Path) -> Option<(PathBuf, PathBuf)> {
    match natamux_core::security::pinned_git_dirs(worktree) {
        Some((_, pinned)) => pinned,
        None => dot_git_dirs(worktree),
    }
}

/// What the `.git` of `worktree` names.
fn dot_git_dirs(worktree: &Path) -> Option<(PathBuf, PathBuf)> {
    let dot_git = worktree.join(".git");
    let meta = std::fs::metadata(&dot_git).ok()?;
    if meta.is_dir() {
        return Some((dot_git.clone(), dot_git));
    }
    // A linked worktree: `.git` is a file with `gitdir: <path>`, and that folder names the
    // shared one in `commondir`.
    let text = std::fs::read_to_string(&dot_git).ok()?;
    let target = text.trim_end().strip_prefix("gitdir: ")?;
    let git_dir = worktree.join(target);
    let common = match std::fs::read_to_string(git_dir.join("commondir")) {
        Ok(text) => git_dir.join(text.trim_end()),
        Err(_) => git_dir.clone(),
    };
    Some((git_dir, common))
}

/// The git folder of a linked worktree and its shared folder, both canonical, for a sandbox
/// grant. `.git` and `commondir` are files the worktree's agent can rewrite, so they are only a
/// hint: the git folder must be `<common>/worktrees/<name>`, `commondir` must name that same
/// `<common>`, `<common>` must hold `HEAD`, `objects` and `refs`, and the git folder's `gitdir`
/// must name this worktree's `.git` back. None for a checkout with its own `.git` folder.
pub fn linked_git_dirs(worktree: &Path) -> Option<(PathBuf, PathBuf)> {
    let real = |path: &Path| std::fs::canonicalize(path).ok();
    let (git_dir, common) = dot_git_dirs(worktree)?;
    let git_dir = real(&git_dir)?;
    let parent = git_dir.parent()?;
    if parent.file_name()? != "worktrees" {
        return None;
    }
    let shared = parent.parent()?.to_path_buf();
    if real(&common)? != shared {
        return None;
    }
    let back = std::fs::read_to_string(git_dir.join("gitdir")).ok()?;
    if real(&git_dir.join(back.trim_end()))? != real(&worktree.join(".git"))? {
        return None;
    }
    let is_repo = shared.join("HEAD").is_file()
        && shared.join("objects").is_dir()
        && shared.join("refs").is_dir();
    is_repo.then_some((git_dir, shared))
}

/// The branch a checkout is on, or None when HEAD is detached.
pub fn current_branch(cwd: &Path) -> Option<String> {
    // Diff stats and graphs ask this on every read: at the top of a checkout or a task
    // worktree, its HEAD file says it without a git process. Anything else (a subfolder) asks git.
    if let Some((git_dir, _)) = git_dirs(cwd)
        && let Ok(head) = std::fs::read_to_string(git_dir.join("HEAD"))
    {
        let head = head.trim_end();
        if let Some(name) = head.strip_prefix("ref: refs/heads/") {
            return (!name.is_empty()).then(|| name.to_string());
        }
        if !head.starts_with("ref: ") {
            return None;
        }
    }
    let name = git(
        cwd,
        &["symbolic-ref", "--quiet", "--short", "HEAD"],
        None,
        &[],
    )
    .ok()?;
    let name = js_trim(&name);
    (!name.is_empty()).then(|| name.to_string())
}

/// The top folder of the repository that holds `path`. Fails with a GitError when it is not in one.
pub fn repository_root(path: &Path) -> Result<String, GitError> {
    let output = git(path, &["rev-parse", "--show-toplevel"], None, &[])?;
    Ok(js_trim(&output).to_string())
}

#[cfg(test)]
#[path = "exec_tests.rs"]
mod tests;
