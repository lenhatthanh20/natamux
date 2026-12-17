#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::Ordering;

use natamux_git::test_support::{TempDir, run_git, test_repo};
use natamux_proto::workspaces::symbols::DefinitionQuery;

use super::*;
use crate::shared::event_bus::{DaemonMessage, EventBus};
use crate::shared::jobs::{Clock, system_clock};
use crate::workspaces::symbols::resolve::definitions;

thread_local! {
    static STOP_AFTER: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

thread_local! {
    static DETACH_AFTER: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// Whether the build on this thread stops after `chunk`, as a quit would.
pub fn stops_after(repo: &RepoIndex, chunk: usize) -> bool {
    if DETACH_AFTER.with(|detach| detach.get() == Some(chunk)) {
        repo.detach();
    }
    STOP_AFTER.with(|stop| stop.get() == Some(chunk))
}

pub fn jobs() -> Arc<Jobs> {
    Arc::new(Jobs::new(None, system_clock()))
}

pub fn write(dir: &Path, path: &str, text: &str) {
    let file = dir.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

pub fn commit_all(dir: &Path) {
    run_git(dir, &["add", "--all"]);
    run_git(dir, &["commit", "-m", "work"]);
}

pub fn found(worktree: &WorktreeIndex, name: &str, want: &str) -> Vec<(String, u32)> {
    let query = DefinitionQuery {
        name: name.into(),
        want: want.into(),
        ..DefinitionQuery::default()
    };
    let list = definitions(&worktree.snapshot(), &query, &Types::default());
    list.hits
        .into_iter()
        .map(|hit| (hit.path, hit.row))
        .collect()
}

fn built(dir: &Path) -> (Arc<RepoIndex>, Arc<WorktreeIndex>) {
    let repo = RepoIndex::new("demo", None);
    let worktree = WorktreeIndex::new(dir.to_path_buf(), &repo);
    worktree.ensure_fresh(&jobs(), Some("")).unwrap();
    (repo, worktree)
}

#[test]
fn finds_a_definition_and_follows_a_move_a_new_file_and_a_removed_file() {
    let (_root, dir) = test_repo();
    write(&dir, "src/a.rs", "fn load() {}\n");
    write(&dir, "src/b.rs", "fn only_b() {}\n");
    commit_all(&dir);
    let (_repo, worktree) = built(&dir);
    assert_eq!(
        found(&worktree, "load", "function"),
        [("src/a.rs".to_string(), 0)]
    );
    assert_eq!(worktree.state().state, "ready");

    // Move `load` down, add a file, remove a tracked file.
    write(
        &dir,
        "src/a.rs",
        &format!("{}fn load() {{}}\n", "\n".repeat(10)),
    );
    write(&dir, "src/c.rs", "fn fresh() {}\n");
    std::fs::remove_file(dir.join("src/b.rs")).unwrap();
    worktree.mark_stale();
    worktree.ensure_fresh(&jobs(), Some("")).unwrap();
    assert_eq!(
        found(&worktree, "load", "function"),
        [("src/a.rs".to_string(), 10)]
    );
    assert_eq!(found(&worktree, "fresh", "function").len(), 1);
    assert!(found(&worktree, "only_b", "function").is_empty());
}

#[test]
fn a_commit_is_seen_after_a_stale_mark() {
    let (_root, dir) = test_repo();
    write(&dir, "a.rs", "fn one() {}\n");
    commit_all(&dir);
    let (_repo, worktree) = built(&dir);
    write(&dir, "a.rs", "fn two() {}\n");
    commit_all(&dir);
    worktree.mark_stale();
    worktree.ensure_fresh(&jobs(), None).unwrap();
    assert!(found(&worktree, "one", "any").is_empty());
    assert_eq!(found(&worktree, "two", "any").len(), 1);
}

#[test]
fn writes_only_mark_and_git_is_asked_when_a_request_comes() {
    let (_root, dir) = test_repo();
    write(&dir, "a.rs", "fn one() {}\n");
    commit_all(&dir);
    let (_repo, worktree) = built(&dir);
    let calls = || worktree.status_calls.load(Ordering::SeqCst);
    assert_eq!(calls(), 1);
    for n in 0..50 {
        write(&dir, "a.rs", &format!("fn one() {{}} // {n}\n"));
        worktree.mark_stale();
    }
    assert_eq!(calls(), 1);
    worktree.state();
    assert_eq!(calls(), 1);
    worktree.ensure_fresh(&jobs(), None).unwrap();
    assert_eq!(calls(), 2);
    worktree.ensure_fresh(&jobs(), None).unwrap();
    assert_eq!(calls(), 2);
}

#[test]
fn a_request_before_the_first_build_ends_waits_for_it() {
    let (_root, dir) = test_repo();
    write(&dir, "a.rs", "fn one() {}\n");
    commit_all(&dir);
    let repo = RepoIndex::new("demo", None);
    let worktree = WorktreeIndex::new(dir.clone(), &repo);
    assert_eq!(worktree.state().state, "none");
    let (first, second) = (Arc::clone(&worktree), Arc::clone(&worktree));
    let (one, two) = (jobs(), jobs());
    let a = std::thread::spawn(move || first.ensure_fresh(&one, None));
    let b = std::thread::spawn(move || second.ensure_fresh(&two, None));
    a.join().unwrap().unwrap();
    b.join().unwrap().unwrap();
    // One build served both.
    assert_eq!(worktree.status_calls.load(Ordering::SeqCst), 1);
    assert_eq!(found(&worktree, "one", "any").len(), 1);
}

#[test]
fn big_minified_and_not_indexed_files_are_skipped() {
    let (_root, dir) = test_repo();
    write(&dir, "good.js", "function good() {}\n");
    let big = format!("function big() {{}}\n{}", "// pad\n".repeat(200_000));
    write(&dir, "big.js", &big);
    write(&dir, "app.min.js", "function mini() {}\n");
    write(&dir, "style.css", "a { color: red; }\n");
    commit_all(&dir);
    let (_repo, worktree) = built(&dir);
    assert_eq!(worktree.snapshot().files.len(), 1);
    assert_eq!(found(&worktree, "good", "any").len(), 1);
    assert!(found(&worktree, "big", "any").is_empty());
    assert!(found(&worktree, "mini", "any").is_empty());
}

#[test]
fn custom_extensions_come_from_the_types_map_and_a_change_rereads_only_those_blobs() {
    let (_root, dir) = test_repo();
    write(&dir, "a.phpx", "<?php\nclass Foo { function save() {} }\n");
    write(&dir, "b.php", "<?php\nclass Bar { function save() {} }\n");
    commit_all(&dir);
    let repo = RepoIndex::new("demo", None);
    let worktree = WorktreeIndex::new(dir.clone(), &repo);
    let parsed = || repo.parsed.load(Ordering::SeqCst);

    worktree.ensure_fresh(&jobs(), Some("phpx:PHP")).unwrap();
    assert_eq!(found(&worktree, "Foo", "class").len(), 1);
    assert_eq!(parsed(), 2);
    worktree.ensure_fresh(&jobs(), Some("")).unwrap();
    assert!(found(&worktree, "Foo", "class").is_empty());
    assert_eq!(found(&worktree, "Bar", "class").len(), 1);
    assert_eq!(parsed(), 2);
    worktree.ensure_fresh(&jobs(), Some("phpx:PHP")).unwrap();
    assert_eq!(found(&worktree, "Foo", "class").len(), 1);
    // The blobs are in the store already: nothing was parsed again.
    assert_eq!(parsed(), 2);
}

fn many_files(dir: &Path, count: usize) {
    for n in 0..count {
        write(
            dir,
            &format!("src/f{n}.js"),
            &format!("function load{n}() {{}}\n"),
        );
    }
    commit_all(dir);
}

fn capture(bus: &Arc<EventBus>) -> Arc<Mutex<Vec<DaemonMessage>>> {
    let messages: Arc<Mutex<Vec<DaemonMessage>>> = Arc::default();
    let sink = Arc::clone(&messages);
    bus.subscribe(move |message| sink.lock().unwrap().push(message.clone()));
    messages
}

#[test]
fn a_second_worktree_shares_the_blobs_and_a_small_refresh_is_no_job() {
    let (root, dir) = test_repo();
    many_files(&dir, 250);
    let bus = EventBus::new();
    let messages = capture(&bus);
    // A clock that stands still: only the first progress message may go out.
    let clock: Clock = Arc::new(|| 5_000_000);
    let jobs = Arc::new(Jobs::new(Some(bus), clock));
    let repo = RepoIndex::new("demo", None);

    let main = WorktreeIndex::new(dir.clone(), &repo);
    main.ensure_fresh(&jobs, None).unwrap();
    assert_eq!(repo.parsed.load(Ordering::SeqCst), 250);
    let told = messages.lock().unwrap().clone();
    let progress: Vec<_> = told
        .iter()
        .filter_map(|message| match message {
            DaemonMessage::JobsChanged { jobs } => jobs.first().cloned(),
            _ => None,
        })
        .collect();
    assert!(
        progress
            .iter()
            .all(|job| job.kind == "index" && job.task_id.is_none())
    );
    assert!(progress.iter().all(|job| job.label == "Indexing demo"));
    assert!(progress.iter().any(|job| job.progress.is_some()));
    // Start, one progress message, end.
    assert!(told.len() <= 3, "{} messages", told.len());
    assert!(jobs.list().is_empty());

    let second_dir = root.path().join("second");
    run_git(
        &dir,
        &[
            "worktree",
            "add",
            "-b",
            "other",
            second_dir.to_str().unwrap(),
        ],
    );
    write(
        &second_dir,
        "src/f0.js",
        "function changed() {}\n// longer\n",
    );
    let before = told.len();
    let second = WorktreeIndex::new(second_dir, &repo);
    second.ensure_fresh(&jobs, None).unwrap();
    // Only the changed file was parsed, and no job showed.
    assert_eq!(repo.parsed.load(Ordering::SeqCst), 251);
    assert_eq!(messages.lock().unwrap().len(), before);
    assert_eq!(found(&second, "changed", "any").len(), 1);
    assert!(found(&second, "load0", "any").is_empty());
    assert_eq!(found(&second, "load1", "any").len(), 1);
}

#[test]
fn the_blob_file_serves_a_new_daemon_without_parsing() {
    let (root, dir) = test_repo();
    many_files(&dir, 30);
    let file = root.path().join("symbols").join("demo.jsonl");
    let first = RepoIndex::new("demo", Some(file.clone()));
    let worktree = WorktreeIndex::new(dir.clone(), &first);
    worktree.ensure_fresh(&jobs(), None).unwrap();
    assert_eq!(first.parsed.load(Ordering::SeqCst), 30);

    let again = RepoIndex::new("demo", Some(file));
    let worktree = WorktreeIndex::new(dir, &again);
    worktree.ensure_fresh(&jobs(), None).unwrap();
    assert_eq!(again.parsed.load(Ordering::SeqCst), 0);
    assert_eq!(found(&worktree, "load3", "any").len(), 1);
}

#[test]
fn a_git_error_is_given_back_and_the_next_request_tries_again() {
    let dir = TempDir::new("symbols-no-repo");
    let repo = RepoIndex::new("demo", None);
    let worktree = WorktreeIndex::new(dir.path().to_path_buf(), &repo);
    assert!(worktree.ensure_fresh(&jobs(), None).is_err());
    assert!(worktree.ensure_fresh(&jobs(), None).is_err());
    assert_eq!(worktree.status_calls.load(Ordering::SeqCst), 2);
    assert_eq!(worktree.state().state, "none");
}

/// T-0438 B-E3: a build stopped after a chunk kept that chunk on disk; the next start goes on
/// and parses no stored blob again.
#[test]
fn a_build_stopped_after_a_chunk_goes_on_at_the_next_start() {
    let (root, dir) = test_repo();
    many_files(&dir, CHUNK + 20);
    let file = root.path().join("symbols").join("demo.jsonl");
    let first = RepoIndex::new("demo", Some(file.clone()));
    let worktree = WorktreeIndex::new(dir.clone(), &first);
    STOP_AFTER.with(|stop| stop.set(Some(0)));
    let stopped = worktree.ensure_fresh(&jobs(), None);
    STOP_AFTER.with(|stop| stop.set(None));
    assert!(stopped.is_err());
    assert_eq!(first.parsed.load(Ordering::SeqCst), CHUNK as u64);

    let again = RepoIndex::new("demo", Some(file));
    let worktree = WorktreeIndex::new(dir, &again);
    worktree.ensure_fresh(&jobs(), None).unwrap();
    assert_eq!(again.parsed.load(Ordering::SeqCst), 20);
    assert_eq!(worktree.snapshot().files.len(), CHUNK + 20);
    assert_eq!(found(&worktree, "load0", "any").len(), 1);
    let last = format!("load{}", CHUNK + 19);
    assert_eq!(found(&worktree, &last, "any").len(), 1);
}

/// T-0469 B3: the index is turned off during a build: it ends before the last chunk.
#[test]
fn a_build_ends_when_the_index_is_detached_between_chunks() {
    let (_root, dir) = test_repo();
    many_files(&dir, CHUNK * 3);
    let repo = RepoIndex::new("demo", None);
    let worktree = WorktreeIndex::new(dir, &repo);
    DETACH_AFTER.with(|detach| detach.set(Some(0)));
    let ended = worktree.ensure_fresh(&jobs(), None);
    DETACH_AFTER.with(|detach| detach.set(None));
    assert!(ended.is_err());
    assert!(repo.is_detached());
    assert_eq!(repo.parsed.load(Ordering::SeqCst), CHUNK as u64);
    assert_eq!(worktree.state().state, "none");
}

/// T-0438 B-E5: a refresh works out no live set of all worktrees while the store did not grow.
#[test]
fn a_refresh_builds_no_live_set_while_the_store_did_not_grow() {
    let (_root, dir) = test_repo();
    write(&dir, "a.rs", "fn one() {}\n");
    commit_all(&dir);
    let (repo, worktree) = built(&dir);
    for n in 0..5 {
        write(&dir, "a.rs", &format!("fn one() {{}} // {n}\n"));
        worktree.mark_stale();
        worktree.ensure_fresh(&jobs(), None).unwrap();
    }
    assert_eq!(repo.live_builds.load(Ordering::SeqCst), 0);
    assert_eq!(found(&worktree, "one", "any").len(), 1);
}

/// T-0441: a tracked file edited while a long build ran was parsed from disk and kept under the
/// blob id of its committed text, for every worktree of the project.
#[test]
fn a_file_written_after_the_plan_is_not_the_blob_of_the_plan() {
    let dir = TempDir::new("written-since");
    let file = dir.path().join("a.php");
    std::fs::write(&file, "<?php\n").unwrap();
    let hour = std::time::Duration::from_secs(3600);
    let now = SystemTime::now();
    assert!(written_since(&file, now - hour));
    assert!(!written_since(&file, now + hour));
    assert!(!written_since(&dir.path().join("gone.php"), now - hour));
}
