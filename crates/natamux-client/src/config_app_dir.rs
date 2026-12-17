//! `NATAMUX_APP_DIR`: the whole app folder in another place, for a second app in a sandbox.

use std::path::PathBuf;

/// Moves the whole app folder, used as is: a manual test runs a second app beside the real one.
pub const APP_DIR_VAR: &str = "NATAMUX_APP_DIR";

/// `NATAMUX_APP_DIR` on `os` (`std::env::consts::OS`): None when unset or empty. A relative path
/// is an error, so a typo never falls back to the real folder.
pub fn app_dir_for(
    os: &str,
    var: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Result<Option<PathBuf>, String> {
    let Some(value) = var(APP_DIR_VAR).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let text = value.to_string_lossy();
    let absolute = if os == "windows" {
        let bytes = text.as_bytes();
        text.starts_with("\\\\")
            || (bytes.len() > 2
                && bytes[0].is_ascii_alphabetic()
                && bytes[1] == b':'
                && matches!(bytes[2], b'\\' | b'/'))
    } else {
        text.starts_with('/')
    };
    if absolute {
        Ok(Some(PathBuf::from(value)))
    } else {
        Err(format!("{APP_DIR_VAR} must be an absolute path"))
    }
}

/// `app_dir_for` on this OS. The app and the CLI call it at start to stop on a relative path.
pub fn app_dir() -> Result<Option<PathBuf>, String> {
    app_dir_for(std::env::consts::OS, |name| std::env::var_os(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app_dir_env(value: &str) -> impl Fn(&str) -> Option<std::ffi::OsString> + '_ {
        move |name| (name == APP_DIR_VAR).then(|| value.into())
    }

    #[test]
    fn the_app_dir_is_used_as_is_when_absolute() {
        assert_eq!(
            app_dir_for("macos", app_dir_env("/tmp/sandbox/natamux")),
            Ok(Some(PathBuf::from("/tmp/sandbox/natamux")))
        );
        assert_eq!(
            app_dir_for("linux", app_dir_env("/home/an/box")),
            Ok(Some(PathBuf::from("/home/an/box")))
        );
        for path in ["C:\\box\\natamux", "D:/box", "\\\\server\\share"] {
            assert_eq!(
                app_dir_for("windows", app_dir_env(path)),
                Ok(Some(PathBuf::from(path)))
            );
        }
    }

    #[test]
    fn an_unset_or_empty_app_dir_is_ignored() {
        assert_eq!(app_dir_for("macos", |_| None), Ok(None));
        assert_eq!(app_dir_for("linux", app_dir_env("")), Ok(None));
        assert_eq!(app_dir_for("windows", app_dir_env("")), Ok(None));
    }

    #[test]
    fn a_relative_app_dir_is_an_error_not_the_real_folder() {
        let error = Err("NATAMUX_APP_DIR must be an absolute path".to_string());
        assert_eq!(app_dir_for("macos", app_dir_env("box")), error);
        assert_eq!(app_dir_for("linux", app_dir_env("./box")), error);
        assert_eq!(app_dir_for("windows", app_dir_env("box\\natamux")), error);
        assert_eq!(app_dir_for("windows", app_dir_env("C:box")), error);
        assert_eq!(app_dir_for("windows", app_dir_env("/box")), error);
    }
}
