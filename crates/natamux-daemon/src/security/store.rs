//! The daemon's side of `security.json`: one `Source` for the routes and the rules, the body of
//! `GET /security`, the checks of a save, and `security.changed` when the state moves.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use natamux_core::security::{
    OUTSIDE_CHANGE_WARNING, REMOVE_MERGED_DAYS, SecurityState, Source, data_in, installed,
    isolation_of, isolation_value, read_value, to_text, view_of,
};
use serde_json::{Value, json};

use crate::shared::event_bus::{DaemonMessage, EventBus};

pub struct SecurityStore {
    pub source: Arc<Source>,
    /// The generation the last `security.changed` told.
    told: AtomicU64,
}

impl SecurityStore {
    /// The settings the daemon binary installed for `mode()`, else the data folder's own: a
    /// test daemon reads its settings without changing the mode of other tests.
    pub fn open(data_dir: &Path) -> Arc<SecurityStore> {
        let source = installed()
            .filter(|source| source.path().parent() == Some(data_dir))
            .unwrap_or_else(|| Arc::new(Source::open(data_dir)));
        let told = AtomicU64::new(source.generation());
        Arc::new(SecurityStore { source, told })
    }

    pub fn state(&self) -> SecurityState {
        self.source.current()
    }

    /// Sends `security.changed` once per change of the state.
    pub fn tell(&self, bus: &EventBus) {
        let now = self.source.generation();
        if self.told.swap(now, Ordering::SeqCst) == now {
            return;
        }
        let state = self.source.current();
        if state.warning.as_deref() == Some(OUTSIDE_CHANGE_WARNING)
            && let Some(data_dir) = self.source.path().parent()
        {
            let event = "security.outside-change";
            crate::privacy::audit::write(data_dir, event, "security.json", "kept-stricter");
        }
        bus.publish(DaemonMessage::SecurityChanged {
            strict: state.mode.is_strict(),
            warning: state.warning,
        });
    }

    /// The save of `PUT /security`.
    pub fn save(&self, body: &Value) -> Result<SecurityState, String> {
        let text = with_isolation_kept(checked_text(body)?, body, self.source.path());
        let text = with_network_kept(text, body, self.source.path());
        let text = with_data_kept(text, body, self.source.path());
        let text = with_days_kept(text, body, self.source.path());
        self.source
            .write(&text)
            .map_err(|error| format!("security.json could not be written: {error}"))
    }
}

/// The file text of a `PUT /security` body: the shape of `security.json`. A key looser than the
/// Strict default is refused instead of dropped, so the user sees what did not apply.
pub fn checked_text(body: &Value) -> Result<String, String> {
    let Some(keys) = body.as_object() else {
        return Err("Send the security settings as a JSON object".into());
    };
    if !keys.get("strict").is_some_and(Value::is_boolean) {
        return Err("strict must be true or false".into());
    }
    let state = read_value(body);
    if !state.ignored.is_empty() {
        return Err(format!(
            "These keys can only be stricter than the Strict default: {}",
            state.ignored.join(", ")
        ));
    }
    Ok(to_text(&state.mode))
}

/// `isolation` is its own setting, which the Security page does not show: a save keeps the
/// file's own unless the body sets it. It applies at the next start.
pub fn with_isolation_kept(text: String, body: &Value, file: &Path) -> String {
    let kept = match body.get("isolation") {
        Some(_) => Some(isolation_of(body)),
        None => std::fs::read_to_string(file)
            .ok()
            .and_then(|old| serde_json::from_str::<Value>(&old).ok())
            .filter(|old| old.get("isolation").is_some())
            .map(|old| isolation_of(&old)),
    };
    let Some(settings) = kept else {
        return text;
    };
    let Ok(mut value) = serde_json::from_str::<Value>(&text) else {
        return text;
    };
    if let Some(keys) = value.as_object_mut() {
        keys.insert("isolation".into(), isolation_value(&settings));
    }
    serde_json::to_string_pretty(&value).unwrap_or(text)
}

/// `network` is its own setting too: a save keeps the file's own unless the body sets it. It is
/// kept as written; reading it fails closed on a bad value.
pub fn with_network_kept(text: String, body: &Value, file: &Path) -> String {
    with_key_kept(text, body, file, "network")
}

/// `data` that a save leaves out stays as the file has it, but with the `retentionDays` in force:
/// the reason is the one of `with_days_kept`.
fn with_data_kept(text: String, body: &Value, file: &Path) -> String {
    let text = with_key_kept(text, body, file, "data");
    if body.get("data").is_some() {
        return text;
    }
    let days = file.parent().map_or(0, |dir| data_in(dir).retention_days);
    let Ok(mut value) = serde_json::from_str::<Value>(&text) else {
        return text;
    };
    let Some(data) = value.get_mut("data").and_then(Value::as_object_mut) else {
        return text;
    };
    if days == 0 {
        data.remove("retentionDays");
    } else {
        data.insert("retentionDays".into(), days.into());
    }
    serde_json::to_string_pretty(&value).unwrap_or(text)
}

/// `REMOVE_MERGED_DAYS` that a save leaves out stays as it is in force, not as the file has it:
/// a save of something else must not switch on days that came from an outside change.
fn with_days_kept(text: String, body: &Value, file: &Path) -> String {
    if body.get(REMOVE_MERGED_DAYS).is_some() {
        return with_key_kept(text, body, file, REMOVE_MERGED_DAYS);
    }
    let folder = file.parent();
    let days = folder.map_or(0, |dir| data_in(dir).remove_merged_days);
    if days == 0 {
        return text;
    }
    let in_force = json!({ REMOVE_MERGED_DAYS: days });
    with_key_kept(text, &in_force, file, REMOVE_MERGED_DAYS)
}

/// A top-level key that a save may leave out (`network`, `data`): the body's own, else the
/// file's.
pub fn with_key_kept(text: String, body: &Value, file: &Path, key: &str) -> String {
    let kept = match body.get(key) {
        Some(set) => Some(set.clone()),
        None => std::fs::read_to_string(file)
            .ok()
            .and_then(|old| serde_json::from_str::<Value>(&old).ok())
            .and_then(|old| old.get(key).cloned()),
    };
    let (Some(set), Ok(mut value)) = (kept, serde_json::from_str::<Value>(&text)) else {
        return text;
    };
    if let Some(keys) = value.as_object_mut() {
        keys.insert(key.into(), set);
    }
    serde_json::to_string_pretty(&value).unwrap_or(text)
}

/// The body of `GET /security` and `PUT /security`. No secrets: task tokens may read it.
pub fn security_body(state: &SecurityState) -> Value {
    serde_json::to_value(view_of(state)).unwrap_or(Value::Null)
}

/// Reads the file once per second while the daemon runs, so an outside change is told at once
/// and not only at the next decision. Ends with the daemon.
pub fn watch(store: &Arc<SecurityStore>, bus: &Arc<EventBus>) {
    let (store, bus) = (Arc::downgrade(store), Arc::downgrade(bus));
    let spawned = std::thread::Builder::new()
        .name("security-watch".into())
        .spawn(move || {
            loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
                let (Some(store), Some(bus)) = (store.upgrade(), bus.upgrade()) else {
                    return;
                };
                store.source.check_now();
                store.tell(&bus);
            }
        });
    if let Err(error) = spawned {
        eprintln!("The security settings are not watched: {error}");
    }
}

/// The store of a starting daemon, watched.
pub fn start(data_dir: &Path, bus: &Arc<EventBus>) -> Arc<SecurityStore> {
    let store = SecurityStore::open(data_dir);
    watch(&store, bus);
    store
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
