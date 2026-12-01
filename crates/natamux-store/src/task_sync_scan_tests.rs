use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, AtomicU32, AtomicUsize};

use natamux_proto::tasks::task::Task;
use serde_json::json;

use super::*;
use crate::task_files::{serialize_task, write_task_file};
use crate::task_index::TaskIndex;

fn make_task(id: &str, title: &str) -> Task {
    Task {
        id: id.into(),
        title: title.into(),
        priority: "normal".into(),
        stage: "implement".into(),
        stages: vec![json!("implement")],
        created_at: "2026-10-08T09:00:00.000Z".into(),
        updated_at: "2026-10-08T09:00:00.000Z".into(),
        ..Task::default()
    }
}

fn folder() -> PathBuf {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let folder = std::env::temp_dir().join(format!(
        "natamux-scan-{}-{}",
        std::process::id(),
        COUNT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

/// A started sync with T-0001 on disk, a clock the test moves and a count of file reloads.
fn counted_sync(dir: &Path) -> (TaskSync, Arc<AtomicI64>, Arc<AtomicUsize>) {
    write_task_file(dir, &make_task("T-0001", "One")).unwrap();
    let time = Arc::new(AtomicI64::new(10_000));
    let clock = Arc::clone(&time);
    let reloads = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&reloads);
    let index = TaskIndex::open(Path::new(":memory:")).unwrap();
    let mut sync = TaskSync::new(
        dir,
        index,
        Arc::new(move || clock.load(Ordering::SeqCst)),
        Box::new(move |_| {
            counted.fetch_add(1, Ordering::SeqCst);
        }),
    );
    sync.init().unwrap();
    (sync, time, reloads)
}

fn started_sync(dir: &Path) -> (TaskSync, Arc<AtomicI64>) {
    let (sync, time, _) = counted_sync(dir);
    (sync, time)
}

fn by_hand(dir: &Path, id: &str, title: &str) {
    let text = serialize_task(&make_task(id, title));
    std::fs::write(task_file_path(dir, id), text).unwrap();
}

#[test]
fn a_file_added_or_edited_by_hand_shows_after_the_scan() {
    let dir = folder();
    let (mut sync, time) = started_sync(&dir);
    by_hand(&dir, "T-0001", "One, edited by hand");
    by_hand(&dir, "T-0002", "Two");
    // Not due yet: nothing is read.
    sync.check_folder();
    assert_eq!(sync.tasks.len(), 1);
    time.fetch_add(LIST_CHECK_MS, Ordering::SeqCst);
    sync.check_folder();
    assert_eq!(sync.tasks["T-0001"].title, "One, edited by hand");
    assert_eq!(sync.tasks["T-0002"].title, "Two");
}

#[test]
fn a_file_a_writer_holds_is_skipped() {
    let dir = folder();
    let (mut sync, time) = started_sync(&dir);
    sync.defer_writes();
    sync.store(make_task("T-0001", "Newer"), &[], true).unwrap();
    let writes = sync.take_writes().unwrap();
    by_hand(&dir, "T-0001", "Older text on disk");
    time.fetch_add(LIST_CHECK_MS, Ordering::SeqCst);
    // The write is pending: the pass leaves the file alone.
    sync.check_folder();
    assert_eq!(sync.tasks["T-0001"].title, "Newer");
    assert!(writes.run().result.is_ok());
    assert_eq!(sync.tasks["T-0001"].title, "Newer");
}

#[test]
fn a_write_since_the_snapshot_is_not_read_back_over() {
    let dir = folder();
    let (mut sync, time, reloads) = counted_sync(&dir);
    time.fetch_add(LIST_CHECK_MS, Ordering::SeqCst);
    let job = sync.folder_job().unwrap();
    // The daemon writes after the snapshot: the pass sees a file that differs from it.
    sync.store(make_task("T-0001", "Daemon text"), &[], true)
        .unwrap();
    let found = job.run();
    sync.apply_folder(found);
    assert_eq!(sync.tasks["T-0001"].title, "Daemon text");
    assert_eq!(reloads.load(Ordering::SeqCst), 0);
}

fn is_owned<T: 'static>(_: &T) {}

#[test]
fn the_disk_pass_works_from_the_snapshot_alone_and_only_one_runs() {
    let dir = folder();
    let (mut sync, time) = started_sync(&dir);
    by_hand(&dir, "T-0002", "Two");
    time.fetch_add(LIST_CHECK_MS, Ordering::SeqCst);
    let job = sync.folder_job().unwrap();
    // The job holds no borrow of the store: it is 'static, and the store is used meanwhile.
    is_owned(&job);
    time.fetch_add(LIST_CHECK_MS, Ordering::SeqCst);
    assert!(sync.folder_job().is_none());
    sync.check_folder();
    assert_eq!(sync.tasks.len(), 1);
    let found = job.run();
    drop(job);
    sync.apply_folder(found);
    assert_eq!(sync.tasks["T-0002"].title, "Two");
    time.fetch_add(LIST_CHECK_MS, Ordering::SeqCst);
    assert!(sync.folder_job().is_some());
}
