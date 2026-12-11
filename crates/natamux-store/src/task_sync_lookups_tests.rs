use natamux_proto::tasks::task::Task;

use super::*;

fn task(id: &str, workspace: Option<&str>, parent: Option<&str>, depends_on: &[&str]) -> Task {
    Task {
        id: id.into(),
        workspace: workspace.map(Into::into),
        parent_id: parent.map(Into::into),
        depends_on: depends_on.iter().map(|id| id.to_string()).collect(),
        ..Task::default()
    }
}

fn ids<'a>(found: impl Iterator<Item = &'a String>) -> Vec<&'a str> {
    found.map(String::as_str).collect()
}

#[test]
fn finds_the_tasks_of_the_deepest_folder_that_holds_a_path() {
    let mut lookups = TaskLookups::default();
    lookups.put(None, &task("T-0001", Some("/repo"), None, &[]));
    lookups.put(None, &task("T-0002", Some("/repo/wt/a/"), None, &[]));
    lookups.put(None, &task("T-0003", Some("/repo/./wt/a"), None, &[]));
    lookups.put(None, &task("T-0004", Some("/"), None, &[]));
    let holding = |path: &str| {
        let parts = folder_parts(path);
        lookups
            .deepest_holding(&parts)
            .map(|found| ids(found.iter()))
    };
    assert_eq!(holding("/repo/wt/a/src"), Some(vec!["T-0002", "T-0003"]));
    assert_eq!(holding("/repo/wt/b"), Some(vec!["T-0001"]));
    assert_eq!(holding("/repo"), Some(vec!["T-0001"]));
    assert_eq!(holding("/repository"), None);
    assert_eq!(holding("/"), None);
}

#[test]
fn a_changed_task_leaves_its_old_folder_parent_and_dependencies() {
    let mut lookups = TaskLookups::default();
    let old = task("T-0002", Some("/w/a"), Some("T-0001"), &["T-0003"]);
    lookups.put(None, &old);
    assert_eq!(ids(lookups.children_of("T-0001")), ["T-0002"]);
    assert_eq!(ids(lookups.dependents_of("T-0003")), ["T-0002"]);

    let new = task("T-0002", Some("/w/b"), None, &["T-0004"]);
    lookups.put(Some(&old), &new);
    assert!(lookups.deepest_holding(&folder_parts("/w/a")).is_none());
    assert!(lookups.deepest_holding(&folder_parts("/w/b")).is_some());
    assert_eq!(lookups.children_of("T-0001").count(), 0);
    assert_eq!(lookups.dependents_of("T-0003").count(), 0);
    assert_eq!(ids(lookups.dependents_of("T-0004")), ["T-0002"]);

    lookups.remove(&new);
    assert!(lookups.deepest_holding(&folder_parts("/w/b")).is_none());
    assert_eq!(lookups.dependents_of("T-0004").count(), 0);
}

#[test]
fn keeps_the_highest_default_number_in_memory_or_on_disk() {
    let mut lookups = TaskLookups::default();
    assert_eq!(lookups.highest_number(), 0);
    lookups.put(None, &task("T-0002", None, None, &[]));
    lookups.note_id("T-0007");
    lookups.note_id("ABC-0099");
    assert_eq!(lookups.highest_number(), 7);
    lookups.forget_id("T-0007");
    assert_eq!(lookups.highest_number(), 2);
    lookups.remove(&task("T-0002", None, None, &[]));
    assert_eq!(lookups.highest_number(), 0);
}

fn sync_in_new_folder() -> (TaskSync, std::path::PathBuf) {
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "natamux-lookups-{}-{}",
        std::process::id(),
        COUNT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let index = crate::task_index::TaskIndex::open(std::path::Path::new(":memory:")).unwrap();
    let sync = TaskSync::new(&dir, index, Arc::new(|| 1_000), Box::new(|_| {}));
    (sync, dir)
}

fn stored(id: &str, workspace: &str) -> Task {
    Task {
        title: format!("Title of {id}"),
        priority: "normal".into(),
        stage: "implement".into(),
        stages: vec![serde_json::json!("implement")],
        created_at: "2026-10-08T09:00:00.000Z".into(),
        updated_at: "2026-10-08T09:00:00.000Z".into(),
        ..task(id, Some(workspace), None, &[])
    }
}

#[test]
fn a_change_swaps_the_pointer_and_leaves_the_copy_a_reader_holds() {
    let (mut sync, dir) = sync_in_new_folder();
    sync.store(stored("T-0001", "/w"), &[], true).unwrap();
    let held = Arc::clone(&sync.tasks["T-0001"]);
    let renamed = Task {
        title: "Renamed".into(),
        ..stored("T-0001", "/w")
    };
    sync.store(renamed.clone(), &[], true).unwrap();

    assert_eq!(held.title, "Title of T-0001");
    assert_eq!(*sync.tasks["T-0001"], renamed);
    let on_disk = crate::task_files::read_task_file(&dir, "T-0001").unwrap();
    assert_eq!(on_disk, Some(renamed));
}

#[test]
fn finds_a_task_by_folder_until_it_is_forgotten() {
    let (mut sync, _dir) = sync_in_new_folder();
    sync.store(stored("T-0001", "/w"), &[], true).unwrap();
    sync.store(stored("T-0002", "/w/wt/T-0002"), &[], true)
        .unwrap();

    let found = |sync: &TaskSync, cwd: &str| sync.id_in_folder(cwd);
    assert_eq!(found(&sync, "/w/wt/T-0002/src").as_deref(), Some("T-0002"));
    assert_eq!(found(&sync, "/w/other").as_deref(), Some("T-0001"));
    assert_eq!(found(&sync, "/elsewhere"), None);
    sync.forget("T-0002");
    assert_eq!(found(&sync, "/w/wt/T-0002/src").as_deref(), Some("T-0001"));
    assert_eq!(sync.lookups().highest_number(), 1);
}
