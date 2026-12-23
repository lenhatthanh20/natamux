use std::sync::Mutex;

use natamux_core::security::{OUTSIDE_CHANGE_WARNING, SecurityMode};
use serde_json::json;

use super::*;

fn folder(name: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("natamux-store-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

#[test]
fn a_save_body_needs_strict_and_refuses_looser_keys() {
    assert!(checked_text(&json!([])).is_err());
    assert!(checked_text(&json!({})).is_err());
    assert!(checked_text(&json!({ "strict": "on" })).is_err());
    let looser = checked_text(&json!({ "strict": true, "ciPush": "snapshot" })).unwrap_err();
    assert!(looser.contains("ciPush"), "{looser}");
    let text = checked_text(&json!({ "strict": true, "ciPush": "forbid" })).unwrap();
    assert!(text.contains("\"forbid\""), "{text}");
    let off = checked_text(&json!({ "strict": false })).unwrap();
    assert_eq!(
        read_value(&serde_json::from_str(&off).unwrap()).mode,
        SecurityMode::Personal
    );
}

#[test]
fn the_body_names_each_key_with_blocked_and_reason() {
    let personal = security_body(&SecurityState::default());
    assert_eq!(personal["strict"], false);
    assert_eq!(personal["keys"]["ciPush"]["blocked"], false);
    assert!(personal["keys"]["ciPush"]["reason"].is_null());
    assert!(personal["warning"].is_null());
    let strict = security_body(&read_value(&json!({ "strict": true })));
    assert_eq!(strict["strict"], true);
    assert_eq!(strict["keys"]["agentAutoMode"]["value"], "forbid");
    assert_eq!(strict["keys"]["agentAutoMode"]["blocked"], true);
    assert!(strict["keys"]["agentAutoMode"]["reason"].is_string());
    assert_eq!(strict["keys"]["ciPush"]["value"], "approved-commit");
}

#[test]
fn tells_each_change_once_and_an_outside_edit_with_its_warning() {
    let root = folder("tell");
    let store = SecurityStore::open(&root);
    let bus = EventBus::new();
    let got: Arc<Mutex<Vec<String>>> = Arc::default();
    let sink = Arc::clone(&got);
    bus.subscribe(move |message| sink.lock().unwrap().push(message.to_json()));
    store.tell(&bus);
    assert!(got.lock().unwrap().is_empty());
    store.save(&json!({ "strict": true })).unwrap();
    store.tell(&bus);
    store.tell(&bus);
    assert_eq!(
        got.lock().unwrap().clone(),
        [r#"{"kind":"security.changed","strict":true,"warning":null}"#]
    );
    std::fs::write(root.join("security.json"), r#"{"strict": false}"#).unwrap();
    store.source.check_now();
    store.tell(&bus);
    let last = got.lock().unwrap().last().cloned().unwrap();
    assert!(
        last.contains("\"strict\":true") && last.contains(OUTSIDE_CHANGE_WARNING),
        "{last}"
    );
}

#[test]
fn a_save_keeps_the_isolation_of_the_file_unless_the_body_sets_it() {
    let root = folder("isolation");
    let file = root.join("security.json");
    std::fs::write(&file, r#"{"strict":false,"isolation":{"mode":"required"}}"#).unwrap();
    let store = SecurityStore::open(&root);
    store.save(&json!({ "strict": true })).unwrap();
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(saved["isolation"]["mode"], "required");
    assert_eq!(saved["strict"], true);
    store
        .save(&json!({ "strict": true, "isolation": { "mode": "off" } }))
        .unwrap();
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(saved["isolation"]["mode"], "off");
    let plain = with_isolation_kept("{}".into(), &json!({}), &root.join("missing.json"));
    assert_eq!(plain, "{}");
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_save_keeps_the_days_of_merged_tasks_and_the_data_beside_them() {
    let root = folder("merged-days");
    let file = root.join("security.json");
    let store = SecurityStore::open(&root);
    let read =
        || -> Value { serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap() };
    store
        .save(&json!({ "strict": false, "data": { "retentionDays": 90 } }))
        .unwrap();
    store
        .save(&json!({ "strict": false, "removeMergedWorkspacesDays": 14 }))
        .unwrap();
    store.save(&json!({ "strict": true })).unwrap();
    let saved = read();
    assert_eq!(saved["removeMergedWorkspacesDays"], 14);
    assert_eq!(saved["data"]["retentionDays"], 90);
    store
        .save(&json!({ "strict": true, "removeMergedWorkspacesDays": 0 }))
        .unwrap();
    assert_eq!(read()["removeMergedWorkspacesDays"], 0);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_save_never_switches_on_days_that_natamux_did_not_write() {
    let root = folder("merged-days-outside");
    let file = root.join("security.json");
    let outside = r#"{"strict":false,"removeMergedWorkspacesDays":1}"#;
    let read =
        || -> Value { serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap() };
    // A file made by hand before the first save has no copy to compare with.
    std::fs::write(&file, outside).unwrap();
    let store = SecurityStore::open(&root);
    store.save(&json!({ "strict": false })).unwrap();
    assert!(read().get(REMOVE_MERGED_DAYS).is_none());

    store
        .save(&json!({ "strict": false, "removeMergedWorkspacesDays": 14 }))
        .unwrap();
    std::fs::write(&file, outside).unwrap();
    store.save(&json!({ "strict": true })).unwrap();
    assert!(read().get(REMOVE_MERGED_DAYS).is_none());
    assert_eq!(data_in(&root).remove_merged_days, 0);
    std::fs::remove_dir_all(&root).unwrap();
}

/// Regression: a save of the days of merged tasks took over the retention of a hand edit.
#[test]
fn a_save_never_switches_on_a_retention_that_natamux_did_not_write() {
    let root = folder("retention-outside");
    let file = root.join("security.json");
    let store = SecurityStore::open(&root);
    let days = json!({ "strict": false, "removeMergedWorkspacesDays": 14 });
    let outside = r#"{"strict":false,"data":{"retentionDays":7,"logMaxBytes":9000}}"#;
    // Made by hand before the first save, and changed by hand after one.
    for _ in 0..2 {
        std::fs::write(&file, outside).unwrap();
        store.save(&days).unwrap();
        let data = data_in(&root);
        assert_eq!((data.retention_days, data.remove_merged_days), (0, 14));
        assert_eq!(data.log_max_bytes, 9000);
    }
    store
        .save(&json!({ "strict": false, "data": { "retentionDays": 30 } }))
        .unwrap();
    store.save(&days).unwrap();
    assert_eq!(data_in(&root).retention_days, 30);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_save_keeps_the_network_of_the_file_unless_the_body_sets_it() {
    let root = folder("network");
    let file = root.join("security.json");
    let network = r#"{"strict":false,"network":{"egress":"allowlist","updater":false}}"#;
    std::fs::write(&file, network).unwrap();
    let store = SecurityStore::open(&root);
    store.save(&json!({ "strict": true })).unwrap();
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(saved["network"]["egress"], "allowlist");
    assert_eq!(saved["network"]["updater"], false);
    store
        .save(&json!({ "strict": true, "network": { "egress": "loopback" } }))
        .unwrap();
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(saved["network"]["egress"], "loopback");
    std::fs::remove_dir_all(&root).unwrap();
}
