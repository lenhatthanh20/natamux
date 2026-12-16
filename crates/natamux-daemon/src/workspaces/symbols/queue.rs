//! The build queue of a project and the parse pool of the daemon (T-0434).
//!
//! The builds of one project never run side by side (`serial`), so a blob is never parsed twice.
//! All projects share one pool of parse slots, half of the cores, so agents and terminals keep
//! free cores during a first build.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, Weak};

use natamux_core::workspaces::private_dir::{private_dir, write_private};

use crate::workspaces::symbols::blobs::{BlobKey, BlobStore};
use crate::workspaces::symbols::worktree::WorktreeIndex;

/// The file is only rewritten from this many lines.
const COMPACT_FLOOR: usize = 1_000;

pub struct RepoIndex {
    pub name: String,
    pub store: Mutex<BlobStore>,
    /// Held by the build that runs now.
    pub serial: Mutex<()>,
    /// Files parsed with tree-sitter since the start, for the tests and the log.
    pub parsed: AtomicU64,
    /// How often the live blobs of all worktrees were worked out, for the tests.
    pub live_builds: AtomicU64,
    worktrees: Mutex<Vec<Weak<WorktreeIndex>>>,
    /// The custom extensions of the last request, so background builds use them too.
    types: Mutex<String>,
    types_file: Option<PathBuf>,
    /// The project was removed or the index turned off: nothing is written to disk any more.
    removed: AtomicBool,
}

impl RepoIndex {
    /// `file`: the `.jsonl` of the project; None keeps the index in memory only (tests).
    pub fn new(name: &str, file: Option<PathBuf>) -> Arc<RepoIndex> {
        let types_file = file.as_ref().map(|file| file.with_extension("types"));
        let types = types_file
            .as_ref()
            .and_then(|file| std::fs::read_to_string(file).ok())
            .unwrap_or_default();
        Arc::new(RepoIndex {
            name: name.to_string(),
            // Read on first use, not under the lock of the project list (T-0438 B-E2).
            store: Mutex::new(BlobStore::later(file)),
            serial: Mutex::new(()),
            parsed: AtomicU64::new(0),
            live_builds: AtomicU64::new(0),
            worktrees: Mutex::default(),
            types: Mutex::new(types),
            types_file,
            removed: AtomicBool::new(false),
        })
    }

    pub fn types(&self) -> String {
        self.types
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Keeps the extensions of a request, in memory and on disk. A write that fails only means
    /// the next daemon start builds without them until a request brings them again.
    pub fn remember_types(&self, types: &str) {
        let mut held = self
            .types
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if *held == types {
            return;
        }
        *held = types.to_string();
        if self.removed.load(Ordering::SeqCst) {
            return;
        }
        if let Some(file) = &self.types_file {
            if let Some(dir) = file.parent() {
                drop(private_dir(dir));
            }
            drop(write_private(file, types.as_bytes()));
        }
    }

    /// The project is removed, or the index is turned off. A build that still runs keeps its
    /// blobs in memory only, so the files the caller deletes are not made again.
    pub fn detach(&self) {
        let _types = self
            .types
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.removed.store(true, Ordering::SeqCst);
        // Not `lock_store`: a removed project's file is not read first.
        self.store
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .drop_file();
    }

    pub fn is_detached(&self) -> bool {
        self.removed.load(Ordering::SeqCst)
    }

    /// The store, its file read on the first call.
    pub fn lock_store(&self) -> MutexGuard<'_, BlobStore> {
        let mut store = self
            .store
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        store.load();
        store
    }

    pub fn add_worktree(&self, worktree: &Arc<WorktreeIndex>) {
        let mut list = self
            .worktrees
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        list.retain(|other| other.strong_count() > 0);
        list.push(Arc::downgrade(worktree));
    }

    /// Drops the blobs no worktree uses any more, when the file got big. Called by the build that
    /// holds `serial`. The live blobs of all worktrees are worked out only once the file grew to
    /// twice its size after the last compaction, not after every refresh (T-0438 B-E5).
    pub fn compact(&self) {
        if !self.lock_store().wants_compact(COMPACT_FLOOR) {
            return;
        }
        self.live_builds.fetch_add(1, Ordering::Relaxed);
        let list: Vec<Arc<WorktreeIndex>> = {
            let list = self
                .worktrees
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            list.iter().filter_map(Weak::upgrade).collect()
        };
        let mut live: HashSet<BlobKey> = HashSet::new();
        for worktree in &list {
            live.extend(worktree.live_keys());
        }
        self.lock_store().compact(&live, COMPACT_FLOOR);
    }
}

/// The parse slots of the daemon.
pub struct ParsePool {
    size: usize,
    free: Mutex<usize>,
    freed: Condvar,
}

struct Slot<'a>(&'a ParsePool);

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        let mut free = self
            .0
            .free
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *free += 1;
        self.0.freed.notify_one();
    }
}

/// Half of the cores, at least one.
pub fn pool_size() -> usize {
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    (cores / 2).max(1)
}

/// The pool all builds of the daemon share.
pub fn pool() -> &'static ParsePool {
    static POOL: OnceLock<ParsePool> = OnceLock::new();
    POOL.get_or_init(|| ParsePool::new(pool_size()))
}

impl ParsePool {
    pub fn new(size: usize) -> ParsePool {
        ParsePool {
            size,
            free: Mutex::new(size),
            freed: Condvar::new(),
        }
    }

    fn take(&self) -> Slot<'_> {
        let mut free = self
            .free
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        while *free == 0 {
            free = self
                .freed
                .wait(free)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
        *free -= 1;
        Slot(self)
    }

    /// Runs `work` for each item on up to `size` threads, never more than `size` runs at once in
    /// the whole daemon. `after` runs on the thread after each item. The results keep the order
    /// of the items.
    pub fn run<I: Sync, O: Send>(
        &self,
        items: &[I],
        work: impl Fn(&I) -> O + Sync,
        after: impl Fn() + Sync,
    ) -> Vec<O> {
        let next = AtomicUsize::new(0);
        let done: Mutex<Vec<(usize, O)>> = Mutex::new(Vec::with_capacity(items.len()));
        std::thread::scope(|scope| {
            for _ in 0..self.size.min(items.len()) {
                scope.spawn(|| {
                    loop {
                        let at = next.fetch_add(1, Ordering::Relaxed);
                        let Some(item) = items.get(at) else {
                            break;
                        };
                        let out = {
                            let _slot = self.take();
                            work(item)
                        };
                        after();
                        done.lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                            .push((at, out));
                    }
                });
            }
        });
        let mut done = done
            .into_inner()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        done.sort_by_key(|(at, _)| *at);
        done.into_iter().map(|(_, out)| out).collect()
    }
}

#[cfg(test)]
#[path = "queue_tests.rs"]
mod tests;
