//! The Natamux app on this machine, as the `natamux` command finds it outside a task terminal.

use std::ffi::OsString;
use std::net::IpAddr;

use super::{APP_PORT_FILE, APP_TOKEN_FILE, Config, app_folder_from, base_url_of, url_from_port};

impl Config {
    /// `NATAMUX_URL`, else the port the app saved, else the default address, with the saved token
    /// of the app. `var` looks up the command's environment.
    /// None without a saved token, and where it must not be used: in a task's terminal
    /// (`NATAMUX_TASK_ID` set), so an agent keeps its own rights, and for an address that is not
    /// loopback, where the token would travel in clear text.
    pub fn of_app(var: impl Fn(&str) -> Option<OsString>) -> Option<Config> {
        let text = |name: &str| {
            var(name)
                .map(|value| value.to_string_lossy().trim().to_string())
                .filter(|value| !value.is_empty())
        };
        if text("NATAMUX_TASK_ID").is_some() {
            return None;
        }
        let folder = app_folder_from(&var)?;
        let read = |name: &str| std::fs::read_to_string(folder.join(name)).ok();
        let saved_port = || url_from_port(&read(APP_PORT_FILE)?);
        let base_url = base_url_of(|name| text(name).or_else(saved_port)).ok()?;
        if !is_loopback(&base_url) {
            return None;
        }
        let token = read(APP_TOKEN_FILE)?.trim().to_string();
        (!token.is_empty()).then_some(Config { base_url, token })
    }
}

/// Reads the host as `http::request` does, so the address checked is the address called.
fn is_loopback(base_url: &str) -> bool {
    let Ok(uri) = base_url.parse::<hyper::Uri>() else {
        return false;
    };
    let host = uri.host().unwrap_or_default().trim_matches(['[', ']']);
    host.eq_ignore_ascii_case("localhost")
        || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::*;
    use crate::config::{APP_DIR_VAR, DEFAULT_URL};

    /// An app folder with a saved token, removed at the end of the test.
    struct AppFolder(PathBuf);

    impl AppFolder {
        fn new(name: &str) -> AppFolder {
            let dir =
                std::env::temp_dir().join(format!("natamux-of-app-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(APP_TOKEN_FILE), "saved\n").unwrap();
            AppFolder(dir)
        }

        fn find(&self, more: &[(&str, &str)]) -> Option<Config> {
            find_in(&self.0, more)
        }
    }

    impl Drop for AppFolder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn find_in(folder: &Path, more: &[(&str, &str)]) -> Option<Config> {
        Config::of_app(|name| {
            if name == APP_DIR_VAR {
                return Some(folder.into());
            }
            more.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.into())
        })
    }

    fn config(base_url: &str) -> Option<Config> {
        Some(Config {
            base_url: base_url.into(),
            token: "saved".into(),
        })
    }

    #[test]
    fn finds_the_saved_port_and_token() {
        let app = AppFolder::new("port");
        assert_eq!(app.find(&[]), config(DEFAULT_URL));
        std::fs::write(app.0.join(APP_PORT_FILE), "21720").unwrap();
        assert_eq!(app.find(&[]), config("http://127.0.0.1:21720"));
        assert_eq!(
            app.find(&[("NATAMUX_URL", " http://localhost:9000/ ")]),
            config("http://localhost:9000")
        );
    }

    #[test]
    fn the_saved_token_goes_to_a_loopback_address_only() {
        let app = AppFolder::new("loopback");
        for url in ["http://127.0.0.9", "http://[::1]:1", "http://LOCALHOST"] {
            assert_eq!(app.find(&[("NATAMUX_URL", url)]), config(url));
        }
        for url in [
            "http://10.0.0.2:4317",
            "http://example.test:4317",
            "http://127.0.0.1.example.test",
            "http://127.0.0.1@example.test",
            "http://0.0.0.0:4317",
            "https://127.0.0.1:4317",
            "http://",
        ] {
            assert_eq!(app.find(&[("NATAMUX_URL", url)]), None, "{url}");
        }
    }

    #[test]
    fn a_task_terminal_never_gets_the_saved_token() {
        let app = AppFolder::new("task");
        assert_eq!(app.find(&[("NATAMUX_TASK_ID", "T-1")]), None);
    }

    #[test]
    fn no_saved_token_is_none() {
        let app = AppFolder::new("blank");
        std::fs::write(app.0.join(APP_TOKEN_FILE), " \n").unwrap();
        assert_eq!(app.find(&[]), None);
        assert_eq!(find_in(&app.0.join("missing"), &[]), None);
        assert_eq!(Config::of_app(|_| None), None);
    }
}
