//! The PATH of the user's login shell, which the desktop app sends after the daemon started. The
//! daemon serves at once; only a program that is spawned waits for it. `set_var` is never used:
//! threads already run, so it is not safe.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::js::{is_js_space, js_trim};

enum State {
    /// Until the deadline; then the inherited PATH stays.
    Pending(Instant),
    Done(Option<String>),
}

/// Not pending is `Done(None)`, so a process that expects no PATH never waits.
pub struct LoginPath {
    state: Mutex<State>,
    ready: Condvar,
}

impl LoginPath {
    pub const fn new() -> Self {
        Self {
            state: Mutex::new(State::Done(None)),
            ready: Condvar::new(),
        }
    }

    /// The PATH is coming: `wait` holds for it at most `within`.
    pub fn expect(&self, within: Duration) {
        *self.state.lock().unwrap_or_else(PoisonError::into_inner) =
            State::Pending(Instant::now() + within);
    }

    /// The first answer wins. None keeps the inherited PATH.
    pub fn set(&self, path: Option<String>) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(*state, State::Pending(_)) {
            *state = State::Done(path);
            self.ready.notify_all();
        }
    }

    pub fn wait(&self) -> Option<String> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        while let State::Pending(deadline) = *state {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                *state = State::Done(None);
                self.ready.notify_all();
                break;
            }
            state = self
                .ready
                .wait_timeout(state, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        match &*state {
            State::Done(path) => path.clone(),
            State::Pending(_) => None,
        }
    }
}

impl Default for LoginPath {
    fn default() -> Self {
        Self::new()
    }
}

pub static LOGIN_PATH: LoginPath = LoginPath::new();

pub fn expect(within: Duration) {
    LOGIN_PATH.expect(within);
}

pub fn set(path: Option<String>) {
    LOGIN_PATH.set(path);
}

pub fn wait() -> Option<String> {
    LOGIN_PATH.wait()
}

/// For a program that must see the login PATH (git-lfs and gh from Homebrew). Waits for it.
pub fn apply(command: &mut Command) {
    apply_from(&LOGIN_PATH, command);
}

pub fn apply_from(cell: &LoginPath, command: &mut Command) {
    if let Some(path) = cell.wait() {
        command.env("PATH", path);
    }
}

/// Whether the program of a command line (its first word, `"…"` quotes taken off) is installed:
/// found on the login PATH, or the daemon's own PATH before the login one came. Starts no process.
/// shortcut: an alias or a function of the user's shell is not found, so that program counts as
/// not installed; asking the shell instead would start a login shell for each check.
pub fn is_on_path(program: &str) -> bool {
    program_file(program).is_some()
}

/// The file that the program of a command line is, found as `is_on_path` tells.
pub fn program_file(program: &str) -> Option<PathBuf> {
    let path = wait()
        .or_else(|| std::env::var("PATH").ok())
        .unwrap_or_default();
    program_file_on(program, &path)
}

/// The same on a given PATH, such as the one a terminal gets.
pub fn program_file_on(program: &str, path: &str) -> Option<PathBuf> {
    let pathext = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD;.PS1".into());
    find_program(first_word(program), path, &pathext, cfg!(windows))
}

fn first_word(line: &str) -> &str {
    let line = js_trim(line);
    match line.strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or(""),
        None => line.split(is_js_space).next().unwrap_or(""),
    }
}

/// The file `word` names: as a path when it has a separator, else in a folder of `path`.
/// On Windows a name without an extension also tries each ending of `pathext` (`.EXE;.CMD`).
pub fn find_program(word: &str, path: &str, pathext: &str, windows: bool) -> Option<PathBuf> {
    if word.is_empty() {
        return None;
    }
    if word.contains('/') || (windows && word.contains('\\')) {
        return existing_file(Path::new(word), pathext, windows);
    }
    let separator = if windows { ';' } else { ':' };
    path.split(separator)
        .filter(|folder| !folder.is_empty())
        .find_map(|folder| existing_file(&Path::new(folder).join(word), pathext, windows))
}

fn existing_file(file: &Path, pathext: &str, windows: bool) -> Option<PathBuf> {
    // The endings first: npm puts a shell script `claude`, which Windows cannot run, beside
    // `claude.cmd`.
    let with_ending = (windows && file.extension().is_none()).then(|| {
        pathext
            .split(';')
            .map(|ending| ending.trim_start_matches('.'))
            .filter(|ending| !ending.is_empty())
            .map(|ending| file.with_extension(ending))
            .find(|file| file.is_file())
    });
    with_ending
        .flatten()
        .or_else(|| file.is_file().then(|| file.to_path_buf()))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    const LONG: Duration = Duration::from_secs(30);

    #[test]
    fn not_pending_never_waits() {
        let cell = LoginPath::new();
        let started = Instant::now();
        assert_eq!(cell.wait(), None);
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn first_set_wins_and_wait_then_returns_at_once() {
        let cell = LoginPath::new();
        cell.expect(LONG);
        cell.set(Some("/opt/bin:/usr/bin".into()));
        cell.set(Some("/late".into()));
        assert_eq!(cell.wait().as_deref(), Some("/opt/bin:/usr/bin"));
        assert_eq!(cell.wait().as_deref(), Some("/opt/bin:/usr/bin"));
    }

    #[test]
    fn a_waiter_wakes_when_the_path_is_set() {
        let cell = Arc::new(LoginPath::new());
        cell.expect(LONG);
        let waiter = {
            let cell = Arc::clone(&cell);
            std::thread::spawn(move || cell.wait())
        };
        std::thread::sleep(Duration::from_millis(20));
        cell.set(Some("/p".into()));
        assert_eq!(waiter.join().ok().flatten().as_deref(), Some("/p"));
    }

    #[test]
    fn gives_none_at_the_deadline_and_ignores_a_late_path() {
        let cell = LoginPath::new();
        cell.expect(Duration::from_millis(20));
        assert_eq!(cell.wait(), None);
        cell.set(Some("/late".into()));
        assert_eq!(cell.wait(), None);
    }

    #[test]
    fn none_from_the_reader_ends_the_wait() {
        let cell = LoginPath::new();
        cell.expect(LONG);
        cell.set(None);
        assert_eq!(cell.wait(), None);
    }

    #[test]
    fn apply_sets_the_path_of_a_command() {
        let cell = LoginPath::new();
        cell.expect(LONG);
        cell.set(Some("/opt/bin".into()));
        let mut command = Command::new("git");
        apply_from(&cell, &mut command);
        let path = command
            .get_envs()
            .find(|(name, _)| *name == "PATH")
            .and_then(|(_, value)| value.map(|v| v.to_os_string()));
        assert_eq!(path.as_deref(), Some(std::ffi::OsStr::new("/opt/bin")));
        let mut plain = Command::new("git");
        apply_from(&LoginPath::new(), &mut plain);
        assert_eq!(plain.get_envs().count(), 0);
    }

    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("natamux-path-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    // Unix paths: `:` splits the PATH and `/` marks a path.
    #[cfg(unix)]
    #[test]
    fn finds_a_program_in_a_later_folder_of_the_path() {
        let (empty, bin) = (folder("empty"), folder("bin"));
        std::fs::write(bin.join("codex"), "").unwrap();
        let path = format!("{}::{}", empty.display(), bin.display());
        assert_eq!(
            find_program("codex", &path, "", false),
            Some(bin.join("codex"))
        );
        assert_eq!(find_program("claude", &path, "", false), None);
        assert_eq!(find_program("", &path, "", false), None);
        // A folder of that name is not a program.
        std::fs::create_dir_all(bin.join("gemini")).unwrap();
        assert_eq!(find_program("gemini", &path, "", false), None);
    }

    #[cfg(unix)]
    #[test]
    fn checks_the_file_of_a_program_given_as_a_path() {
        let bin = folder("as-path");
        let file = bin.join("my-claude");
        std::fs::write(&file, "").unwrap();
        let word = file.to_string_lossy().into_owned();
        assert_eq!(find_program(&word, "", "", false), Some(file));
        let gone = format!("{word}-gone");
        assert_eq!(find_program(&gone, "/usr/bin", "", false), None);
    }

    #[test]
    fn tries_each_ending_of_pathext_on_windows() {
        let bin = folder("pathext");
        std::fs::write(bin.join("claude.CMD"), "").unwrap();
        let path = bin.to_string_lossy().into_owned();
        let cmd = Some(bin.join("claude.CMD"));
        assert_eq!(find_program("claude", &path, ".EXE;.CMD", true), cmd);
        assert_eq!(find_program("claude", &path, ".EXE", true), None);
        assert_eq!(find_program("claude", &path, ".EXE;.CMD", false), None);
        // The shell script of npm beside it is not the one Windows runs.
        std::fs::write(bin.join("claude"), "").unwrap();
        assert_eq!(find_program("claude", &path, ".EXE;.CMD", true), cmd);
    }

    #[test]
    fn looks_a_program_line_up_on_the_given_path_only() {
        let (empty, bin) = (folder("given-empty"), folder("given"));
        let name = if cfg!(windows) { "codex.cmd" } else { "codex" };
        std::fs::write(bin.join(name), "").unwrap();
        let on = |dir: &Path| program_file_on("codex --model x", &dir.to_string_lossy());
        assert!(on(&bin).is_some());
        assert_eq!(on(&empty), None);
    }

    #[test]
    fn takes_the_first_word_of_a_program_line() {
        assert_eq!(first_word("  claude --model opus"), "claude");
        assert_eq!(
            first_word("\"/opt/my tools/codex\" exec"),
            "/opt/my tools/codex"
        );
        assert_eq!(first_word(""), "");
    }
}
