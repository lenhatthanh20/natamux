//! Paired phones, `<data dir>/mobile/devices.json`. Only the SHA-256 hash of a device token is
//! stored, so a copy of the file lets no one in.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use natamux_core::js::iso_now;
use natamux_core::workspaces::private_dir::{private_dir, write_private};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use super::settings::folder;
use crate::terminals::session_lifecycle::random_id;

/// Last-seen is saved at most this often per device.
const TOUCH_EVERY: Duration = Duration::from_secs(60);
const MAX_NAME: usize = 40;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Device {
    id: String,
    name: String,
    hash: String,
    created_at: String,
    last_seen: String,
    /// The push address of the phone's browser while its alerts are on. Who holds it can alert
    /// the phone, so it is never logged or listed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    push: Option<String>,
}

pub struct Devices {
    file: PathBuf,
    list: Mutex<Vec<Device>>,
    touched: Mutex<Vec<(String, Instant)>>,
}

fn hash_of(token: &str) -> String {
    let digest = Sha256::digest(token.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

/// No leading dash: the CLI would read such an id as an option.
fn device_id() -> String {
    loop {
        let id = random_id(6);
        if !id.starts_with('-') {
            return id;
        }
    }
}

impl Devices {
    pub fn open(data_dir: &Path) -> Devices {
        let file = folder(data_dir).join("devices.json");
        let list = std::fs::read_to_string(&file)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        Devices {
            file,
            list: Mutex::new(list),
            touched: Mutex::default(),
        }
    }

    fn save(&self, list: &[Device]) -> std::io::Result<()> {
        if let Some(parent) = self.file.parent() {
            private_dir(parent)?;
        }
        let text = serde_json::to_string_pretty(list).map_err(std::io::Error::other)?;
        // Write beside, then rename: a failed write never leaves a cut file.
        let temp = self.file.with_extension("json.tmp");
        write_private(&temp, text.as_bytes())?;
        std::fs::rename(&temp, &self.file)
    }

    /// Makes a device and returns its id and its token (shown once, never stored).
    pub fn add(&self, name: &str) -> std::io::Result<(String, String)> {
        let token = random_id(32);
        let id = device_id();
        // One line only: the CLI lists one device per line.
        let name: String = name
            .chars()
            .map(|c| {
                if c.is_control() || c.is_whitespace() {
                    ' '
                } else {
                    c
                }
            })
            .collect::<String>()
            .trim()
            .chars()
            .take(MAX_NAME)
            .collect();
        let name = if name.is_empty() {
            "Phone".into()
        } else {
            name
        };
        let now = iso_now();
        let mut list = self.list.lock().unwrap_or_else(PoisonError::into_inner);
        // Save a candidate first: a failed write must not change the live list.
        let mut next = list.clone();
        next.push(Device {
            id: id.clone(),
            name,
            hash: hash_of(&token),
            created_at: now.clone(),
            last_seen: now,
            push: None,
        });
        self.save(&next)?;
        *list = next;
        Ok((id, token))
    }

    /// The id of the device that owns `token`. Every hash is compared, so the time tells nothing.
    pub fn find_by_token(&self, token: &str) -> Option<String> {
        let wanted = hash_of(token);
        let list = self.list.lock().unwrap_or_else(PoisonError::into_inner);
        let mut found = None;
        for device in list.iter() {
            if bool::from(device.hash.as_bytes().ct_eq(wanted.as_bytes())) {
                found = Some(device.id.clone());
            }
        }
        found
    }

    /// Updates last-seen, written to disk at most once a minute per device.
    pub fn touch(&self, id: &str) {
        let now = Instant::now();
        {
            let mut touched = self.touched.lock().unwrap_or_else(PoisonError::into_inner);
            match touched.iter_mut().find(|(each, _)| each == id) {
                Some((_, at)) if now.duration_since(*at) < TOUCH_EVERY => return,
                Some((_, at)) => *at = now,
                None => touched.push((id.to_string(), now)),
            }
        }
        let mut list = self.list.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(device) = list.iter_mut().find(|device| device.id == id) {
            device.last_seen = iso_now();
            if let Err(error) = self.save(&list) {
                eprintln!("The device list could not be saved: {error}");
            }
        }
    }

    /// False when there was no such device.
    pub fn revoke(&self, id: &str) -> std::io::Result<bool> {
        let mut list = self.list.lock().unwrap_or_else(PoisonError::into_inner);
        let mut next = list.clone();
        next.retain(|device| device.id != id);
        if next.len() == list.len() {
            return Ok(false);
        }
        self.save(&next)?;
        *list = next;
        Ok(true)
    }

    /// Where the alerts of a phone go; None turns them off.
    pub fn set_push(&self, id: &str, endpoint: Option<String>) -> std::io::Result<()> {
        self.change_push(|device| {
            if device.id == id {
                device.push.clone_from(&endpoint);
            }
        })
    }

    /// Turns alerts off for a push address that its service no longer knows.
    pub fn drop_push(&self, endpoint: &str) -> std::io::Result<()> {
        self.change_push(|device| {
            if device.push.as_deref() == Some(endpoint) {
                device.push = None;
            }
        })
    }

    fn change_push(&self, change: impl Fn(&mut Device)) -> std::io::Result<()> {
        let mut list = self.list.lock().unwrap_or_else(PoisonError::into_inner);
        let mut next = list.clone();
        next.iter_mut().for_each(change);
        self.save(&next)?;
        *list = next;
        Ok(())
    }

    /// The id and the push address of each phone with alerts on.
    pub fn push_targets(&self) -> Vec<(String, String)> {
        let list = self.list.lock().unwrap_or_else(PoisonError::into_inner);
        list.iter()
            .filter_map(|device| Some((device.id.clone(), device.push.clone()?)))
            .collect()
    }

    pub fn count(&self) -> usize {
        self.list
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    /// Without the hash and the push address.
    pub fn list(&self) -> Vec<Value> {
        let list = self.list.lock().unwrap_or_else(PoisonError::into_inner);
        list.iter()
            .map(|device| {
                json!({
                    "id": device.id,
                    "name": device.name,
                    "createdAt": device.created_at,
                    "lastSeen": device.last_seen,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nx-dev-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn stores_the_hash_not_the_token_and_revokes() {
        let dir = dir("a");
        let devices = Devices::open(&dir);
        let (id, token) = devices.add("My phone").unwrap();
        assert_eq!(devices.find_by_token(&token), Some(id.clone()));
        assert_eq!(devices.find_by_token("nope"), None);
        let text = std::fs::read_to_string(dir.join("mobile/devices.json")).unwrap();
        assert!(!text.contains(&token));
        assert!(text.contains(&hash_of(&token)));
        let reopened = Devices::open(&dir);
        assert_eq!(reopened.count(), 1);
        assert!(reopened.revoke(&id).unwrap());
        assert!(!reopened.revoke(&id).unwrap());
        assert_eq!(reopened.find_by_token(&token), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_id_never_starts_with_a_dash() {
        for _ in 0..2000 {
            assert!(!device_id().starts_with('-'));
        }
        let dir = dir("d");
        let devices = Devices::open(&dir);
        for _ in 0..300 {
            let (id, _) = devices.add("p").unwrap();
            assert!(!id.starts_with('-'), "{id}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_revoke_keeps_the_device_live_and_after_a_restart() {
        let dir = dir("revoke");
        let devices = Devices::open(&dir);
        let (id, token) = devices.add("Phone").unwrap();
        let file = dir.join("mobile/devices.json");
        // A directory in place of the file makes the rename fail.
        let saved = std::fs::read_to_string(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        assert!(devices.revoke(&id).is_err());
        assert_eq!(devices.find_by_token(&token), Some(id.clone()));
        assert_eq!(devices.count(), 1);
        std::fs::remove_dir(&file).unwrap();
        std::fs::write(&file, saved).unwrap();
        assert!(devices.revoke(&id).unwrap());
        assert_eq!(Devices::open(&dir).find_by_token(&token), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_name_stays_on_one_line_without_terminal_controls() {
        let dir = dir("oneline");
        let devices = Devices::open(&dir);
        devices.add("Mine\nd2  x\u{1b}[31m\r\u{2028}end").unwrap();
        let name = devices.list()[0]["name"].as_str().unwrap().to_string();
        assert!(
            !name.chars().any(|c| c.is_control() || c == '\u{2028}'),
            "{name:?}"
        );
        assert!(name.starts_with("Mine d2") && name.ends_with("end"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn alerts_are_off_until_set_and_end_with_the_address_or_the_phone() {
        let dir = dir("push");
        let devices = Devices::open(&dir);
        let (one, _) = devices.add("One").unwrap();
        let (two, _) = devices.add("Two").unwrap();
        assert!(devices.push_targets().is_empty());
        let text = std::fs::read_to_string(dir.join("mobile/devices.json")).unwrap();
        assert!(!text.contains("\"push\""), "{text}");

        devices.set_push(&one, Some("a".into())).unwrap();
        devices.set_push(&two, Some("b".into())).unwrap();
        assert!(!json!(devices.list()).to_string().contains("\"push\""));
        let devices = Devices::open(&dir);
        let both = [(one.clone(), "a".to_string()), (two.clone(), "b".into())];
        assert_eq!(devices.push_targets(), both);

        devices.drop_push("a").unwrap();
        assert_eq!(devices.push_targets(), both[1..]);
        devices.set_push(&one, Some("c".into())).unwrap();
        devices.set_push(&one, None).unwrap();
        devices.revoke(&two).unwrap();
        assert!(devices.push_targets().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_name_is_cut_to_40_characters() {
        let dir = dir("b");
        let devices = Devices::open(&dir);
        devices.add(&"x".repeat(80)).unwrap();
        assert_eq!(devices.list()[0]["name"].as_str().unwrap().len(), 40);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
