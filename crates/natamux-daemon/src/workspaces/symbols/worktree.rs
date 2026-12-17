//! The code index of one worktree: the blobs of its tracked files (from the index of git, no file
//! reads) plus an overlay of the files git reports as changed or new (T-0434).
//!
//! Freshness is lazy: a write or a HEAD change only marks the worktree stale. The refresh runs
//! when a request comes for a stale worktree, or in the background after a start.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use natamux_git::changes::list_changes;
use natamux_git::tracked::staged_blobs;
use natamux_proto::workspaces::changes::ChangeStatus;
use natamux_proto::workspaces::symbols::IndexState;
use natamux_syntax::languages::Lang;

use crate::shared::jobs::{JobGuard, Jobs};
use crate::workspaces::symbols::blobs::{BlobEntry, BlobKey};
use crate::workspaces::symbols::maps::Maps;
use crate::workspaces::symbols::parse::{Parsed, Types, lang_of, parse_file};
use crate::workspaces::symbols::queue::{RepoIndex, pool};

/// The index has its own cap, not the 20 000 files of Open a file by name.
pub const FILE_CAP: usize = 200_000;
/// A build that parses this many files shows as a job.
pub const JOB_FILES: usize = 200;

pub type Files = Vec<(Arc<str>, Arc<BlobEntry>)>;

/// The first build parses and stores this many files at a time, so its memory peak is one
/// chunk and a quit loses one chunk at most (T-0438 B-E3).
pub const CHUNK: usize = 500;

/// What a worktree defines now. Replaced as a whole by each refresh.
#[derive(Default)]
pub struct Snapshot {
    pub files: Files,
    pub truncated: bool,
    maps: OnceLock<Maps>,
}

impl Snapshot {
    pub fn new(files: Files, truncated: bool) -> Snapshot {
        Snapshot {
            files,
            truncated,
            maps: OnceLock::new(),
        }
    }

    /// The lookup maps, built on the first request after a refresh: a background refresh that no
    /// request reads keeps none.
    pub fn maps(&self) -> &Maps {
        self.maps.get_or_init(|| Maps::build(&self.files))
    }
}

#[derive(Clone)]
struct Overlay {
    mtime: u128,
    size: u64,
    entry: Arc<BlobEntry>,
}

struct Inner {
    snapshot: Arc<Snapshot>,
    overlay: HashMap<Arc<str>, Overlay>,
    built: bool,
    stale: bool,
    /// A refresh is queued or runs. Requests wait for it.
    running: bool,
    /// Counts the stale marks, so a mark during a refresh is not lost.
    epoch: u64,
    error: Option<String>,
    types: String,
}

/// The file was written at `since` or later. A file that cannot be read was not.
fn written_since(path: &Path, since: SystemTime) -> bool {
    let written = std::fs::symlink_metadata(path).and_then(|meta| meta.modified());
    written.is_ok_and(|at| at >= since)
}

struct Work {
    path: Arc<str>,
    abs: PathBuf,
    lang: &'static Lang,
    /// A tracked file: its blob. None: a changed or new file, kept in the overlay.
    oid: Option<String>,
    stamp: (u128, u64),
}

#[derive(Default)]
struct Plan {
    entries: Files,
    overlay: HashMap<Arc<str>, Overlay>,
    work: Vec<Work>,
    truncated: bool,
}

pub struct WorktreeIndex {
    pub path: PathBuf,
    pub repo: Arc<RepoIndex>,
    inner: Mutex<Inner>,
    changed: Condvar,
    done: AtomicU64,
    total: AtomicU64,
    /// How often `git status` ran, for the tests.
    pub status_calls: AtomicU64,
}

/// Frees the worktree for the next refresh, also when this one panics.
struct Running<'a>(&'a WorktreeIndex);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.lock().running = false;
        self.0.changed.notify_all();
    }
}

fn stamp_of(meta: &std::fs::Metadata) -> (u128, u64) {
    let nanos = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_nanos());
    (nanos, meta.len())
}

/// A test stops a build after a chunk, as a quit would.
#[cfg(test)]
fn stopped(repo: &RepoIndex, chunk: usize) -> bool {
    tests::stops_after(repo, chunk)
}

#[cfg(not(test))]
fn stopped(_: &RepoIndex, _: usize) -> bool {
    false
}

fn useful(entry: &BlobEntry) -> bool {
    !entry.defs.is_empty() || entry.facts.is_some()
}

impl WorktreeIndex {
    pub fn new(path: PathBuf, repo: &Arc<RepoIndex>) -> Arc<WorktreeIndex> {
        let made = Arc::new(WorktreeIndex {
            path,
            repo: Arc::clone(repo),
            inner: Mutex::new(Inner {
                snapshot: Arc::default(),
                overlay: HashMap::new(),
                built: false,
                stale: true,
                running: false,
                epoch: 0,
                error: None,
                types: repo.types(),
            }),
            changed: Condvar::new(),
            done: AtomicU64::new(0),
            total: AtomicU64::new(0),
            status_calls: AtomicU64::new(0),
        });
        repo.add_worktree(&made);
        made
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Only marks: no work, no git. Safe on the output path of a terminal.
    pub fn mark_stale(&self) {
        let mut inner = self.lock();
        inner.stale = true;
        inner.epoch += 1;
    }

    pub fn snapshot(&self) -> Arc<Snapshot> {
        Arc::clone(&self.lock().snapshot)
    }

    pub fn live_keys(&self) -> Vec<BlobKey> {
        let snapshot = self.snapshot();
        let tracked = snapshot
            .files
            .iter()
            .filter(|(_, entry)| !entry.oid.is_empty());
        tracked
            .map(|(_, entry)| (Arc::clone(&entry.oid), entry.lang))
            .collect()
    }

    pub fn state(&self) -> IndexState {
        let inner = self.lock();
        let (done, total) = (
            self.done.load(Ordering::Relaxed),
            self.total.load(Ordering::Relaxed),
        );
        let big = total >= JOB_FILES as u64;
        if inner.running && (!inner.built || big) {
            return IndexState {
                state: "building".into(),
                done,
                total,
                ..IndexState::default()
            };
        }
        if inner.built {
            return IndexState {
                state: "ready".into(),
                files: inner.snapshot.files.len() as u64,
                truncated: inner.snapshot.truncated,
                ..IndexState::default()
            };
        }
        IndexState {
            state: "none".into(),
            ..IndexState::default()
        }
    }

    /// A rough size of the snapshot and the overlay, for the memory log of the tests.
    pub fn approx_bytes(&self) -> usize {
        let inner = self.lock();
        let line = std::mem::size_of::<(Arc<str>, Arc<BlobEntry>)>();
        let overlay: usize = inner.overlay.values().map(|o| o.entry.approx_bytes()).sum();
        inner.snapshot.files.len() * line + overlay
    }

    /// Returns when the worktree is built and not stale. Runs the refresh when it must; one
    /// refresh per worktree runs at a time, others wait for it. `types`: the custom extensions
    /// of this request, which the project remembers; None uses the remembered ones (a background
    /// build).
    pub fn ensure_fresh(
        self: &Arc<Self>,
        jobs: &Arc<Jobs>,
        types: Option<&str>,
    ) -> Result<(), String> {
        let wanted = match types {
            Some(types) => {
                self.repo.remember_types(types);
                types.to_string()
            }
            None => self.repo.types(),
        };
        let mut inner = self.lock();
        if inner.types != wanted {
            inner.types = wanted;
            inner.stale = true;
            inner.epoch += 1;
        }
        loop {
            if inner.built && !inner.stale {
                return Ok(());
            }
            if !inner.running {
                break;
            }
            inner = self
                .changed
                .wait(inner)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let (false, Some(error)) = (inner.built, &inner.error) {
                return Err(error.clone());
            }
        }
        inner.running = true;
        inner.error = None;
        let (epoch, types, old) = (inner.epoch, inner.types.clone(), inner.overlay.clone());
        drop(inner);
        let _running = Running(self);
        // One build per project at a time: a blob is never parsed twice.
        let _serial = self
            .repo
            .serial
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let result = self.refresh(jobs, &Types::parse(&types), &old);
        let mut inner = self.lock();
        match result {
            Ok((snapshot, overlay)) => {
                inner.snapshot = Arc::new(snapshot);
                inner.overlay = overlay;
                inner.built = true;
                inner.stale = inner.epoch != epoch;
                drop(inner);
                self.repo.compact();
                Ok(())
            }
            Err(error) => {
                inner.error = Some(error.clone());
                inner.stale = true;
                Err(error)
            }
        }
    }

    fn refresh(
        &self,
        jobs: &Arc<Jobs>,
        types: &Types,
        old: &HashMap<Arc<str>, Overlay>,
    ) -> Result<(Snapshot, HashMap<Arc<str>, Overlay>), String> {
        self.done.store(0, Ordering::Relaxed);
        self.total.store(0, Ordering::Relaxed);
        let planned = SystemTime::now();
        let plan = self.plan(types, old)?;
        let total = plan.work.len();
        self.total.store(total as u64, Ordering::Relaxed);
        let label = format!("Indexing {}", self.repo.name);
        let job = (total >= JOB_FILES).then(|| Jobs::start(jobs, "index", &label, None));
        let Plan {
            mut entries,
            mut overlay,
            work,
            truncated,
        } = plan;
        for (number, chunk) in work.chunks(CHUNK).enumerate() {
            // The index is turned off or the project is removed: stop. The callers tell no
            // failure for a detached index.
            if self.repo.is_detached() {
                return Err("the index is off".into());
            }
            let results = self.parse(chunk, job.as_ref(), planned);
            self.store_chunk(chunk, results, &mut entries, &mut overlay);
            if stopped(&self.repo, number) {
                return Err("stopped by the test".into());
            }
        }
        Ok((Snapshot::new(entries, truncated), overlay))
    }

    fn plan(&self, types: &Types, old: &HashMap<Arc<str>, Overlay>) -> Result<Plan, String> {
        self.status_calls.fetch_add(1, Ordering::SeqCst);
        let (staged, truncated) =
            staged_blobs(&self.path, FILE_CAP).map_err(|error| error.to_string())?;
        let changes = list_changes(&self.path, false).map_err(|error| error.to_string())?;
        let mut gone: HashSet<&str> = HashSet::new();
        let mut touched: Vec<&str> = Vec::new();
        for change in &changes {
            if change.status == ChangeStatus::Deleted {
                gone.insert(&change.path);
            } else {
                touched.push(&change.path);
            }
            if let Some(original) = &change.original_path {
                gone.insert(original);
            }
        }
        let touched_set: HashSet<&str> = touched.iter().copied().collect();
        let mut store = self.repo.lock_store();
        let mut plan = Plan {
            truncated,
            ..Plan::default()
        };
        for (path, oid) in &staged {
            if gone.contains(path.as_str()) || touched_set.contains(path.as_str()) {
                continue;
            }
            let Some(lang) = lang_of(path, types) else {
                continue;
            };
            let name = store.intern(path);
            match store.get(oid, lang.name) {
                Some(entry) if useful(&entry) => plan.entries.push((name, entry)),
                Some(_) => {}
                None => plan.work.push(Work {
                    abs: self.path.join(path),
                    path: name,
                    lang,
                    oid: Some(oid.clone()),
                    stamp: (0, 0),
                }),
            }
        }
        for path in touched {
            let Some(lang) = lang_of(path, types) else {
                continue;
            };
            let abs = self.path.join(path);
            let Some(meta) = std::fs::symlink_metadata(&abs).ok().filter(|m| m.is_file()) else {
                continue;
            };
            let (mtime, size) = stamp_of(&meta);
            let name = store.intern(path);
            match old.get(&name) {
                Some(kept)
                    if (kept.mtime, kept.size) == (mtime, size) && kept.entry.lang == lang.name =>
                {
                    plan.overlay.insert(Arc::clone(&name), kept.clone());
                    if useful(&kept.entry) {
                        plan.entries.push((name, Arc::clone(&kept.entry)));
                    }
                }
                _ => plan.work.push(Work {
                    path: name,
                    abs,
                    lang,
                    oid: None,
                    stamp: (mtime, size),
                }),
            }
        }
        Ok(plan)
    }

    fn parse(
        &self,
        work: &[Work],
        job: Option<&JobGuard>,
        planned: SystemTime,
    ) -> Vec<Option<Parsed>> {
        let total = self.total.load(Ordering::Relaxed);
        let results = pool().run(
            work,
            // A blob is shared by every worktree of the project: a tracked file that was
            // written after the plan is not the blob the plan names, so it is left out. The
            // next refresh sees it as changed and reads it into the overlay.
            |item| {
                let parsed = parse_file(&item.abs, item.lang)?;
                let blob_text = item.oid.is_none() || !written_since(&item.abs, planned);
                blob_text.then_some(parsed)
            },
            || {
                let done = self.done.fetch_add(1, Ordering::Relaxed) + 1;
                if let Some(job) = job
                    && (done.is_multiple_of(32) || done == total)
                {
                    job.set_progress(done, total);
                }
            },
        );
        let parsed = results.iter().flatten().count() as u64;
        self.repo.parsed.fetch_add(parsed, Ordering::Relaxed);
        results
    }

    /// Keeps the parsed files of one chunk: the blobs go to the store (and its file) at once,
    /// the changed files to the overlay; the parse results are dropped.
    fn store_chunk(
        &self,
        work: &[Work],
        results: Vec<Option<Parsed>>,
        entries: &mut Files,
        overlay: &mut HashMap<Arc<str>, Overlay>,
    ) {
        let mut store = self.repo.lock_store();
        let mut fresh: Vec<Arc<BlobEntry>> = Vec::new();
        for (item, parsed) in work.iter().zip(results) {
            // Gone while it was read: it is left out.
            let Some(parsed) = parsed else {
                continue;
            };
            let oid = item.oid.as_deref().unwrap_or("");
            let entry = store.make(oid, item.lang.name, parsed.defs, parsed.facts);
            if item.oid.is_some() {
                fresh.push(Arc::clone(&entry));
            } else {
                let (mtime, size) = item.stamp;
                let kept = Overlay {
                    mtime,
                    size,
                    entry: Arc::clone(&entry),
                };
                overlay.insert(Arc::clone(&item.path), kept);
            }
            if useful(&entry) {
                entries.push((Arc::clone(&item.path), entry));
            }
        }
        // A file that cannot be written leaves it in memory only: the next start parses again.
        let _ = store.add(&fresh);
    }
}

#[cfg(test)]
#[path = "worktree_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "big_tests.rs"]
mod big_tests;
