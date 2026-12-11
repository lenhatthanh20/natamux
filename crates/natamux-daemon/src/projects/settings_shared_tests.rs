use std::fs::{create_dir_all, write};
use std::sync::atomic::{AtomicI64, Ordering};

use natamux_git::test_support::TempDir;
use serde_json::json;

use super::*;

#[test]
fn a_look_in_the_same_second_shares_the_settings_and_a_save_gives_new_ones() {
    let base = TempDir::new("settings-shared");
    let data = base.path().join("data");
    let folder = base.path().join("folder");
    create_dir_all(&data).unwrap();
    create_dir_all(&folder).unwrap();
    let path = folder.to_string_lossy().to_string();
    let list = json!([{ "id": "default", "name": "default", "path": path }]);
    write(data.join("repos.json"), list.to_string()).unwrap();
    let clock = Arc::new(AtomicI64::new(0));
    let ticks = Arc::clone(&clock);
    let repos = Repos::new(&data, Arc::new(move || ticks.load(Ordering::SeqCst)));
    let body = |when: &str| json!({ "tracker": { "createIssue": when } });
    write(folder.join(SETTINGS_FILE), body("never").to_string()).unwrap();

    let first = repos.loaded(None).unwrap();
    let again = repos.loaded(None).unwrap();
    assert!(Arc::ptr_eq(&first, &again));
    // A second later the file is looked at, but it did not change: still no copy.
    clock.fetch_add(1000, Ordering::SeqCst);
    assert!(Arc::ptr_eq(&first, &repos.loaded(None).unwrap()));

    repos.save("default", &body("on-pr"), None).unwrap();
    assert_eq!(repos.settings_of(None).tracker.create_issue, "on-pr");
    assert_eq!(repos.path_of(None).unwrap(), path);
    assert!(repos.get(Some("gone")).is_err());
}

#[test]
fn a_read_that_began_before_a_save_is_not_kept_after_it() {
    let base = TempDir::new("settings-race");
    let data = base.path().join("data");
    let folder = base.path().join("folder");
    create_dir_all(&data).unwrap();
    create_dir_all(&folder).unwrap();
    let path = folder.to_string_lossy().to_string();
    let list = json!([{ "id": "default", "name": "default", "path": path }]);
    write(data.join("repos.json"), list.to_string()).unwrap();
    let repos = Repos::new(&data, Arc::new(|| 0));
    let body = |when: &str| json!({ "tracker": { "createIssue": when } });
    write(folder.join(SETTINGS_FILE), body("never").to_string()).unwrap();

    // The old read: it counted the saves, then read the old file.
    let file = repos.settings_file(None).unwrap();
    let saves = repos.settings_saves.load(Ordering::SeqCst);
    let old = Arc::new(read_file(&file, true));
    repos.save("default", &body("on-pr"), None).unwrap();
    let stale = Cached {
        mtime: None,
        checked_at: 0,
        loaded: old,
    };
    repos.keep_settings(file, stale, saves).unwrap();

    assert_eq!(repos.settings_of(None).tracker.create_issue, "on-pr");
}
