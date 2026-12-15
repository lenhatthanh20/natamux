//! `<data dir>/mobile/settings.json`: whether the phone listener runs, on which port, and which
//! extra host names it accepts. The file exists only after someone turned mobile on.

use std::path::{Path, PathBuf};

use natamux_core::workspaces::private_dir::{private_dir, write_private};
use serde::{Deserialize, Serialize};

pub const DEFAULT_PORT: u16 = 4318;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct MobileSettings {
    pub on: bool,
    pub port: u16,
    pub hosts: Vec<String>,
}

impl Default for MobileSettings {
    fn default() -> Self {
        MobileSettings {
            on: false,
            port: DEFAULT_PORT,
            hosts: Vec::new(),
        }
    }
}

pub fn folder(data_dir: &Path) -> PathBuf {
    data_dir.join("mobile")
}

fn file(data_dir: &Path) -> PathBuf {
    folder(data_dir).join("settings.json")
}

/// A missing or broken file reads as off: a bad file never opens a port.
pub fn load(data_dir: &Path) -> MobileSettings {
    std::fs::read_to_string(file(data_dir))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save(data_dir: &Path, settings: &MobileSettings) -> std::io::Result<()> {
    // Off on a fresh installation changes nothing, so it leaves no folder behind.
    if *settings == MobileSettings::default() && !file(data_dir).exists() {
        return Ok(());
    }
    private_dir(&folder(data_dir))?;
    let text = serde_json::to_string_pretty(settings).map_err(std::io::Error::other)?;
    // Write beside, then rename: a failed write never touches the live file.
    let live = file(data_dir);
    let temp = live.with_extension("json.tmp");
    let done = write_private(&temp, text.as_bytes()).and_then(|()| std::fs::rename(&temp, &live));
    if done.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    done
}

/// A host name as a person types it: letters, digits, dots and dashes.
pub fn host_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 253
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_off_and_a_missing_file_leaves_no_folder() {
        let dir = std::env::temp_dir().join(format!("nx-mobile-set-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(load(&dir), MobileSettings::default());
        assert!(!folder(&dir).exists());
        let on = MobileSettings {
            on: true,
            port: 4400,
            hosts: vec!["mac.tail1.ts.net".into()],
        };
        save(&dir, &on).unwrap();
        assert_eq!(load(&dir), on);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_save_keeps_the_old_file_after_a_reload() {
        let dir = std::env::temp_dir().join(format!("nx-mobile-fail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let old = MobileSettings {
            on: true,
            ..MobileSettings::default()
        };
        save(&dir, &old).unwrap();
        // A directory in the temp file's place makes the write fail.
        std::fs::create_dir(folder(&dir).join("settings.json.tmp")).unwrap();
        let moved = MobileSettings {
            port: 4401,
            ..old.clone()
        };
        assert!(save(&dir, &moved).is_err());
        assert_eq!(load(&dir), old);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saving_the_default_on_a_fresh_install_leaves_no_folder() {
        let dir = std::env::temp_dir().join(format!("nx-mobile-fresh-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        save(&dir, &MobileSettings::default()).unwrap();
        assert!(!folder(&dir).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn host_names_are_plain() {
        assert!(host_ok("mac.tail1234.ts.net"));
        assert!(!host_ok(""));
        assert!(!host_ok("a b"));
        assert!(!host_ok("evil.example/x"));
    }
}
