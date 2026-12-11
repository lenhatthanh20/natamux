#![allow(clippy::unwrap_used)]

use std::sync::atomic::AtomicUsize;

use super::*;

#[test]
fn the_extensions_of_a_request_survive_a_new_store() {
    let dir = natamux_git::test_support::TempDir::new("symbols-types");
    let file = dir.path().join("symbols").join("demo.jsonl");
    let first = RepoIndex::new("demo", Some(file.clone()));
    assert_eq!(first.types(), "");
    first.remember_types("phpx:PHP");
    assert_eq!(RepoIndex::new("demo", Some(file)).types(), "phpx:PHP");
    assert_eq!(RepoIndex::new("demo", None).types(), "");
}

#[test]
fn the_pool_is_half_of_the_cores_and_at_least_one() {
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    assert_eq!(pool_size(), (cores / 2).max(1));
}

#[test]
fn results_keep_the_order_of_the_items() {
    let pool = ParsePool::new(3);
    let items: Vec<usize> = (0..50).collect();
    let after = AtomicUsize::new(0);
    let out = pool.run(
        &items,
        |n| n * 2,
        || {
            after.fetch_add(1, Ordering::SeqCst);
        },
    );
    assert_eq!(out, (0..50).map(|n| n * 2).collect::<Vec<_>>());
    assert_eq!(after.load(Ordering::SeqCst), 50);
}

#[test]
fn never_more_runs_at_once_than_the_pool_has_slots() {
    let pool = ParsePool::new(2);
    let (now, most) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let items = vec![(); 40];
    pool.run(
        &items,
        |_| {
            let here = now.fetch_add(1, Ordering::SeqCst) + 1;
            most.fetch_max(here, Ordering::SeqCst);
            std::thread::sleep(std::time::Duration::from_millis(1));
            now.fetch_sub(1, Ordering::SeqCst);
        },
        || {},
    );
    assert!(most.load(Ordering::SeqCst) <= 2);
}

#[cfg(unix)]
#[test]
fn the_extensions_file_only_the_user_can_read() {
    use std::os::unix::fs::PermissionsExt;
    let dir = natamux_git::test_support::TempDir::new("symbols-types-mode");
    let file = dir.path().join("symbols").join("demo.jsonl");
    RepoIndex::new("demo", Some(file.clone())).remember_types("phpx:PHP");
    let mode =
        |path: &std::path::Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&file.with_extension("types")), 0o600);
    assert_eq!(mode(file.parent().unwrap()), 0o700);
}

/// T-0438 B-E2: a new project index reads its file on first use, not when it is made (under
/// the lock of the project list).
#[test]
fn the_blob_file_is_read_on_first_use() {
    let dir = natamux_git::test_support::TempDir::new("symbols-lazy");
    let file = dir.path().join("symbols").join("demo.jsonl");
    let mut store = BlobStore::open(Some(file.clone()));
    let entry = store.make("o1", "PHP", Vec::new(), None);
    store.add(&[entry]).unwrap();

    let lazy = RepoIndex::new("demo", Some(file.clone()));
    let later = RepoIndex::new("demo", Some(file.clone()));
    std::fs::remove_file(&file).unwrap();
    assert!(lazy.lock_store().is_empty());

    let mut store = BlobStore::open(Some(file.clone()));
    let entry = store.make("o2", "PHP", Vec::new(), None);
    store.add(&[entry]).unwrap();
    assert_eq!(later.lock_store().len(), 1);
}
