//! Where the daemon is and how to sign in.

use std::path::{Path, PathBuf};

use crate::error::ClientError;

#[path = "config_app_dir.rs"]
mod app_dir_var;
pub use app_dir_var::{APP_DIR_VAR, app_dir, app_dir_for};

#[path = "config_of_app.rs"]
mod of_app;

/// The daemon's fallback address when the app has no saved port.
pub const DEFAULT_URL: &str = "http://127.0.0.1:4317";

/// The app's daemon token, inside its user data folder.
const APP_TOKEN_FILE: &str = "daemon-token";

/// The port of the app's running daemon, beside the token. The app removes it when it quits.
const APP_PORT_FILE: &str = "daemon-port";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    /// `http://host:port`, with any path prefix such as `/api`, and no `/` at the end.
    pub base_url: String,
    pub token: String,
}

impl Config {
    /// `NATAMUX_URL` and `NATAMUX_TOKEN`. Without them: the default address and the token of the
    /// Natamux app on this machine, so a client finds the daemon that the app started.
    /// In a task's terminal (`NATAMUX_TASK_ID` set), only `NATAMUX_TOKEN` counts: it is that task's
    /// agent token. The saved file is never read there, so an agent cannot pass a gate with the
    /// user's token; a person runs gate commands from the app or a terminal outside a task.
    pub fn from_env() -> Result<Config, ClientError> {
        Config::from_env_with(None)
    }

    /// `from_env` with the app's own saved token read first.
    pub fn from_env_with(app_file: Option<&Path>) -> Result<Config, ClientError> {
        let saved = app_token_file();
        let files: Vec<&Path> = app_file.into_iter().chain(saved.as_deref()).collect();
        let app_url = app_daemon_url();
        resolve(
            |name| {
                std::env::var(name)
                    .ok()
                    .or_else(|| (name == "NATAMUX_URL").then(|| app_url.clone()).flatten())
            },
            &files,
            |path| std::fs::read_to_string(path).ok(),
        )
    }

    /// The daemon's address with no token yet: Sign in starts from it when no token was found.
    pub fn without_token() -> Result<Config, ClientError> {
        let app_url = app_daemon_url();
        Ok(Config {
            base_url: base_url_of(|name| {
                std::env::var(name)
                    .ok()
                    .or_else(|| (name == "NATAMUX_URL").then(|| app_url.clone()).flatten())
            })?,
            token: String::new(),
        })
    }

    /// The same daemon with another token (the Sign in check).
    pub fn with_token(&self, token: &str) -> Config {
        Config {
            base_url: self.base_url.clone(),
            token: token.trim().to_string(),
        }
    }

    /// The `ws://` address of a daemon path, from `base_url`.
    pub fn ws_url(&self, path_and_query: &str) -> Result<String, ClientError> {
        let rest = self
            .base_url
            .strip_prefix("http://")
            .ok_or_else(|| ClientError::BadUrl(self.base_url.clone()))?;
        Ok(format!("ws://{rest}{path_and_query}"))
    }
}

/// Saves the token the user typed, so the next start finds it. The file is private to the user and
/// is replaced whole, never half written.
pub fn save_access(path: &Path, token: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut partial = path.as_os_str().to_owned();
    partial.push(".partial");
    let partial = PathBuf::from(partial);
    let mut file = open_private(&partial)?;
    std::io::Write::write_all(&mut file, token.trim().as_bytes())?;
    file.sync_all()?;
    std::fs::rename(&partial, path)
}

/// A new file only the user can read from the first byte on: a mode set after the write would
/// leave the token readable by others for a moment. A partial file left by a crash goes first,
/// as it may be wider.
fn open_private(path: &Path) -> std::io::Result<std::fs::File> {
    forget_access(path)?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

/// Removes the saved token. A file that is not there is fine.
pub fn forget_access(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

fn resolve(
    env: impl Fn(&str) -> Option<String>,
    token_files: &[&Path],
    read: impl Fn(&Path) -> Option<String>,
) -> Result<Config, ClientError> {
    let set = |name: &str| {
        env(name)
            .map(|value| value.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    let base_url = base_url_of(&env)?;
    let saved = || {
        token_files.iter().find_map(|path| {
            read(path)
                .map(|text| text.trim().to_string())
                .filter(|token| !token.is_empty())
        })
    };
    let token = if set("NATAMUX_TASK_ID").is_some() {
        set("NATAMUX_TOKEN")
    } else {
        set("NATAMUX_TOKEN").or_else(saved)
    }
    .ok_or(ClientError::NoToken)?;
    Ok(Config { base_url, token })
}

fn base_url_of(env: impl Fn(&str) -> Option<String>) -> Result<String, ClientError> {
    let base_url = env("NATAMUX_URL")
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_URL.to_string())
        .trim_end_matches('/')
        .to_string();
    if base_url.starts_with("http://") {
        Ok(base_url)
    } else {
        Err(ClientError::BadUrl(base_url))
    }
}

fn app_token_file() -> Option<PathBuf> {
    Some(app_folder()?.join(APP_TOKEN_FILE))
}

/// The app's user data folder: `NATAMUX_APP_DIR` when set, else the OS's app data folder plus
/// "Natamux". The daemon's data folder is its `data` folder.
pub fn app_folder() -> Option<PathBuf> {
    app_folder_from(|name| std::env::var_os(name))
}

/// `app_folder` with the environment as a lookup.
fn app_folder_from(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> Option<PathBuf> {
    match app_dir_for(std::env::consts::OS, &var) {
        Ok(Some(folder)) => return Some(folder),
        Err(_) => return None,
        Ok(None) => {}
    }
    let base = if cfg!(target_os = "macos") {
        PathBuf::from(var("HOME")?).join("Library/Application Support")
    } else if cfg!(windows) {
        return windows_folder(&var, Path::exists);
    } else {
        var("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| Some(PathBuf::from(var("HOME")?).join(".config")))?
    };
    Some(base.join("Natamux"))
}

/// The app folder on Windows: `%LOCALAPPDATA%\Natamux`, so a roaming profile never copies tokens
/// and worktrees to a server. An install that has `%APPDATA%\Natamux` and no daemon `data` in the
/// local folder keeps the old one, because worktrees and tasks store absolute paths that a move
/// would break.
pub fn windows_folder(
    var: impl Fn(&str) -> Option<std::ffi::OsString>,
    exists: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let folder = |name: &str| {
        var(name)
            .filter(|value| !value.is_empty())
            .map(|value| PathBuf::from(value).join("Natamux"))
    };
    match (folder("LOCALAPPDATA"), folder("APPDATA")) {
        // The local folder may already hold `Logs` (Save Perf Report), so look for its data.
        (Some(local), Some(roaming)) if !exists(&local.join("data")) && exists(&roaming) => {
            Some(roaming)
        }
        (Some(local), _) => Some(local),
        (None, roaming) => roaming,
    }
}

fn app_daemon_url() -> Option<String> {
    let file = app_token_file()?.with_file_name(APP_PORT_FILE);
    url_from_port(&std::fs::read_to_string(file).ok()?)
}

fn url_from_port(text: &str) -> Option<String> {
    let port = text.trim().parse::<u16>().ok().filter(|port| *port > 0)?;
    Some(format!("http://127.0.0.1:{port}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.to_string())
        }
    }

    const FILE: &str = "/home/me/Natamux/daemon-token";

    fn saved_token(path: &Path) -> Option<String> {
        (path == Path::new(FILE)).then(|| "from-the-file\n".to_string())
    }

    #[test]
    fn the_env_wins() {
        let config = resolve(
            env(&[
                ("NATAMUX_URL", "http://10.0.0.2:5000/api/"),
                ("NATAMUX_TOKEN", " abc "),
            ]),
            &[Path::new(FILE)],
            saved_token,
        )
        .unwrap();
        assert_eq!(config.base_url, "http://10.0.0.2:5000/api");
        assert_eq!(config.token, "abc");
    }

    #[test]
    fn the_app_port_file_supplies_a_loopback_url_only_for_a_valid_port() {
        assert_eq!(
            url_from_port("21720\n"),
            Some("http://127.0.0.1:21720".into())
        );
        assert_eq!(url_from_port("0"), None);
        assert_eq!(url_from_port("65536"), None);
        assert_eq!(url_from_port("bad"), None);
    }

    #[test]
    fn falls_back_to_the_default_url_and_the_electron_token() {
        let config = resolve(env(&[]), &[Path::new(FILE)], saved_token).unwrap();
        assert_eq!(config.base_url, DEFAULT_URL);
        assert_eq!(config.token, "from-the-file");
    }

    // Security T-0224 (S-01): a task terminal read the saved daemon token, so an agent passed
    // gates with the user's token.
    #[test]
    fn in_a_task_terminal_only_the_agent_token_counts_and_no_file_is_read() {
        fn never(path: &Path) -> Option<String> {
            panic!("read {}", path.display())
        }
        let config = resolve(
            env(&[
                ("NATAMUX_TASK_ID", "T-0145"),
                ("NATAMUX_URL", "http://127.0.0.1:4317"),
                ("NATAMUX_TOKEN", "agent-token"),
            ]),
            &[Path::new(FILE)],
            never,
        )
        .unwrap();
        assert_eq!(config.token, "agent-token");
        assert_eq!(config.base_url, "http://127.0.0.1:4317");
        assert_eq!(
            resolve(env(&[("NATAMUX_TASK_ID", "T-1")]), &files(), never),
            Err(ClientError::NoToken)
        );
    }

    #[test]
    fn no_token_anywhere_is_an_error() {
        let none = |_: &Path| None;
        assert_eq!(
            resolve(env(&[("NATAMUX_TOKEN", "  ")]), &[], none),
            Err(ClientError::NoToken)
        );
        let empty = |_: &Path| Some("\n".to_string());
        assert_eq!(
            resolve(env(&[]), &[Path::new(FILE)], empty),
            Err(ClientError::NoToken)
        );
    }

    const APP: &str = "/data/natamux/daemon-access";

    fn both(path: &Path) -> Option<String> {
        match path.to_str()? {
            APP => Some("from-the-app\n".into()),
            FILE => Some("from-the-file\n".into()),
            _ => None,
        }
    }

    fn files() -> [&'static Path; 2] {
        [Path::new(APP), Path::new(FILE)]
    }

    #[test]
    fn the_app_file_comes_before_the_electron_file() {
        let config = resolve(env(&[]), &files(), both).unwrap();
        assert_eq!(config.token, "from-the-app");
        // Outside a task terminal the env still wins.
        let config = resolve(env(&[("NATAMUX_TOKEN", "e")]), &files(), both).unwrap();
        assert_eq!(config.token, "e");
    }

    #[test]
    fn a_blank_app_file_is_skipped() {
        let blank_app = |path: &Path| {
            if path == Path::new(APP) {
                Some(" \n".to_string())
            } else {
                both(path)
            }
        };
        let config = resolve(env(&[]), &files(), blank_app).unwrap();
        assert_eq!(config.token, "from-the-file");
    }

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("natamux-config-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_saved_token_reads_back_trimmed_and_forget_removes_it() {
        let dir = scratch("save");
        let path = dir.join("data").join("daemon-access");
        save_access(&path, "  abc123\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "abc123");
        assert!(!dir.join("data/daemon-access.partial").exists());
        save_access(&path, "next").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "next");
        forget_access(&path).unwrap();
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn the_saved_file_is_private_to_the_user() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("mode");
        let path = dir.join("daemon-access");
        save_access(&path, "t").unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Review 1: the token was written with the default mask and made private only after.
    #[cfg(unix)]
    #[test]
    fn the_partial_file_is_private_before_the_token_is_written() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("partial");
        std::fs::create_dir_all(&dir).unwrap();
        let partial = dir.join("daemon-access.partial");
        std::fs::write(&partial, "old").unwrap();
        std::fs::set_permissions(&partial, std::fs::Permissions::from_mode(0o644)).unwrap();
        let file = open_private(&partial).unwrap();
        let mode = file.metadata().unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(file.metadata().unwrap().len(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn forgetting_a_file_that_is_not_there_is_fine() {
        let dir = scratch("missing");
        assert!(forget_access(&dir.join("nothing")).is_ok());
    }

    #[test]
    fn only_plain_http_is_taken() {
        let result = resolve(
            env(&[
                ("NATAMUX_URL", "https://example.com"),
                ("NATAMUX_TOKEN", "t"),
            ]),
            &[],
            |_| None,
        );
        assert_eq!(
            result,
            Err(ClientError::BadUrl("https://example.com".into()))
        );
    }

    fn windows_env(name: &str) -> Option<std::ffi::OsString> {
        match name {
            "LOCALAPPDATA" => Some("C:\\Users\\an\\AppData\\Local".into()),
            "APPDATA" => Some("C:\\Users\\an\\AppData\\Roaming".into()),
            _ => None,
        }
    }

    #[test]
    fn a_new_windows_install_uses_the_local_folder() {
        let local = PathBuf::from("C:\\Users\\an\\AppData\\Local").join("Natamux");
        assert_eq!(windows_folder(windows_env, |_| false), Some(local.clone()));
        // Both folders there: the local one wins.
        assert_eq!(windows_folder(windows_env, |_| true), Some(local.clone()));
        let only_local = |path: &Path| path.starts_with(&local);
        assert_eq!(windows_folder(windows_env, only_local), Some(local.clone()));
    }

    #[test]
    fn an_old_windows_install_keeps_its_roaming_folder() {
        let roaming = PathBuf::from("C:\\Users\\an\\AppData\\Roaming").join("Natamux");
        let only_roaming = |path: &Path| path == roaming;
        assert_eq!(
            windows_folder(windows_env, only_roaming),
            Some(roaming.clone())
        );
        // A perf report made the local Logs folder, but the data is still in the old one.
        let logs = PathBuf::from("C:\\Users\\an\\AppData\\Local")
            .join("Natamux")
            .join("Logs");
        let roaming_and_logs = |path: &Path| path == roaming || logs.starts_with(path);
        assert_eq!(
            windows_folder(windows_env, roaming_and_logs),
            Some(roaming.clone())
        );
    }

    #[test]
    fn windows_without_a_local_folder_variable_falls_back_to_the_roaming_one() {
        let roaming_only = |name: &str| windows_env(name).filter(|_| name == "APPDATA");
        assert_eq!(
            windows_folder(roaming_only, |_| false),
            Some(PathBuf::from("C:\\Users\\an\\AppData\\Roaming").join("Natamux"))
        );
        assert_eq!(windows_folder(|_| None, |_| true), None);
        let blank = |_: &str| Some(std::ffi::OsString::new());
        assert_eq!(windows_folder(blank, |_| true), None);
    }

    #[test]
    fn makes_websocket_urls() {
        let config = Config {
            base_url: "http://127.0.0.1:4317/api".into(),
            token: "t".into(),
        };
        assert_eq!(
            config.ws_url("/events?token=t").unwrap(),
            "ws://127.0.0.1:4317/api/events?token=t"
        );
    }
}
