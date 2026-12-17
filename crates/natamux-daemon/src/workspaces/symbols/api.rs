//! The code index as the workspace service offers it: the requests of the routes and the
//! background builds (T-0434). A request for a worktree waits until its index is built and fresh.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use natamux_core::workspaces::private_dir::{private_dir, write_private};
use natamux_proto::projects::repo::Repo;
use natamux_proto::tasks::task::Task;
use natamux_proto::workspaces::symbols::{
    DefinitionQuery, IndexState, SymbolList, UsageList, UsageQuery,
};

use crate::shared::event_bus::{DaemonMessage, EventBus};
use crate::workspaces::errors::{WorkspaceError, WorkspaceResult};
use crate::workspaces::service::WorkspaceService;
use crate::workspaces::symbols::free_memory;
use crate::workspaces::symbols::parse::Types;
use crate::workspaces::symbols::queue::RepoIndex;
use crate::workspaces::symbols::resolve;
use crate::workspaces::symbols::resolve_files::with_lines;
use crate::workspaces::symbols::usages::{USAGE_TIME, usages};
use crate::workspaces::symbols::worktree::WorktreeIndex;

/// The indexes of the daemon: one per project, one per worktree.
pub struct Symbols {
    /// Whether adds, new workspaces and the start build in the background. Off in tests.
    background: bool,
    /// The user's switch (T-0468). Shared with the build threads, which stop when it goes off.
    enabled: Arc<AtomicBool>,
    repos: Mutex<HashMap<String, Arc<RepoIndex>>>,
    worktrees: Mutex<HashMap<PathBuf, Arc<WorktreeIndex>>>,
    by_task: Mutex<HashMap<String, Arc<WorktreeIndex>>>,
    /// The number of the newest usages request of each task: an older one stops.
    usage_runs: Mutex<HashMap<String, u64>>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Symbols {
    /// The switch is on while the marker file `<data>/symbols/on` is there.
    pub fn new(background: bool, data_dir: &Path) -> Symbols {
        Symbols {
            background,
            enabled: Arc::new(AtomicBool::new(marker(data_dir).is_file())),
            repos: Mutex::default(),
            worktrees: Mutex::default(),
            by_task: Mutex::default(),
            usage_runs: Mutex::default(),
        }
    }

    pub fn is_on(&self) -> bool {
        self.enabled.load(Ordering::SeqCst)
    }

    /// Keeps the new value, in memory and as the marker file. False: it was the value already.
    /// A marker that cannot be written or deleted only means the next daemon start has the old
    /// value, until the app sends the switch again.
    fn switch(&self, data_dir: &Path, on: bool) -> Result<bool, String> {
        if self.enabled.swap(on, Ordering::SeqCst) == on {
            return Ok(false);
        }
        let file = marker(data_dir);
        let done = if on {
            file.parent()
                .map_or(Ok(()), private_dir)
                .and_then(|()| write_private(&file, b""))
        } else {
            std::fs::remove_file(&file)
        };
        match done {
            Err(error) if on || file.exists() => {
                Err(format!("Could not keep the code index switch: {error}"))
            }
            _ => Ok(true),
        }
    }

    /// The index is turned off: every project and worktree leaves the memory. The files stay;
    /// a build that still runs is detached, so it writes nothing more.
    fn unload_all(&self) {
        let gone = std::mem::take(&mut *locked(&self.repos));
        for repo in gone.values() {
            repo.detach();
        }
        locked(&self.worktrees).clear();
        locked(&self.by_task).clear();
        locked(&self.usage_runs).clear();
    }

    /// The index of a project; its blobs are read from `<data>/symbols/<id>.2.jsonl` on first use.
    pub fn repo(&self, data_dir: &Path, repo: &Repo) -> Arc<RepoIndex> {
        let mut repos = locked(&self.repos);
        let name = format!("{}.2.jsonl", repo.id);
        let file = data_dir.join("symbols").join(name);
        let made = repos.entry(repo.id.clone()).or_insert_with(|| {
            remove_old_files(data_dir, &repo.id);
            RepoIndex::new(&repo.name, Some(file))
        });
        Arc::clone(made)
    }

    fn next_usage_run(&self, task_id: &str) -> u64 {
        let mut runs = locked(&self.usage_runs);
        let number = runs.entry(task_id.to_string()).or_default();
        *number = number.wrapping_add(1);
        *number
    }

    fn is_last_usage_run(&self, task_id: &str, number: u64) -> bool {
        locked(&self.usage_runs).get(task_id) == Some(&number)
    }

    pub fn worktree(&self, repo: &Arc<RepoIndex>, path: &Path) -> Arc<WorktreeIndex> {
        let mut worktrees = locked(&self.worktrees);
        let made = worktrees
            .entry(path.to_path_buf())
            .or_insert_with(|| WorktreeIndex::new(path.to_path_buf(), repo));
        Arc::clone(made)
    }

    /// The workspace of the task may have changed. Only marks: it runs on the output path.
    pub fn mark_stale(&self, task_id: &str) {
        let found = locked(&self.by_task).get(task_id).cloned();
        if let Some(worktree) = found {
            worktree.mark_stale();
        }
    }

    /// Drops the overlay of a deleted task's worktree; the blobs stay for the others.
    pub fn forget(&self, path: &Path) {
        let Some(gone) = locked(&self.worktrees).remove(path) else {
            return;
        };
        locked(&self.by_task).retain(|_, worktree| !Arc::ptr_eq(worktree, &gone));
    }

    /// The worktrees that hold an index, for tests.
    pub fn worktree_count(&self) -> usize {
        locked(&self.worktrees).len()
    }

    /// A removed project: its index, its worktrees and its two files go.
    pub fn forget_repo(&self, data_dir: &Path, id: &str) {
        if let Some(gone) = locked(&self.repos).remove(id) {
            gone.detach();
            locked(&self.worktrees).retain(|_, worktree| !Arc::ptr_eq(&worktree.repo, &gone));
            locked(&self.by_task).retain(|_, worktree| !Arc::ptr_eq(&worktree.repo, &gone));
        }
        let file = data_dir.join("symbols").join(format!("{id}.2.jsonl"));
        // A file that stays is only read again if a project with the same id comes back.
        drop(std::fs::remove_file(file.with_extension("types")));
        drop(std::fs::remove_file(file));
        remove_old_files(data_dir, id);
    }

    fn attach(&self, task_id: &str, worktree: &Arc<WorktreeIndex>) {
        locked(&self.by_task).insert(task_id.to_string(), Arc::clone(worktree));
    }
}

fn marker(data_dir: &Path) -> PathBuf {
    data_dir.join("symbols").join("on")
}

/// The index before T-0443 (`<id>.jsonl`): its blobs lack the new kinds, so it is never read.
fn remove_old_files(data_dir: &Path, id: &str) {
    let old = data_dir.join("symbols").join(format!("{id}.jsonl"));
    drop(std::fs::remove_file(old.with_extension("types")));
    drop(std::fs::remove_file(old));
}

/// The app shows one toast for a build that failed.
fn tell_index_failed(bus: &EventBus, worktree: &WorktreeIndex, error: &str) {
    bus.publish(DaemonMessage::IndexFailed {
        repo: worktree.repo.name.clone(),
        reason: error.to_string(),
    });
}

impl WorkspaceService {
    fn index_of(&self, task: &Task, path: &Path) -> WorkspaceResult<Arc<WorktreeIndex>> {
        let repo = self.repos.get(task.repo.as_deref())?;
        let index = self.symbols.repo(&self.data_dir, &repo);
        let worktree = self.symbols.worktree(&index, path);
        self.symbols.attach(&task.id, &worktree);
        Ok(worktree)
    }

    /// The index of the task's worktree. `Conflict` when it has none or it is gone.
    fn index_for(&self, task_id: &str) -> WorkspaceResult<Arc<WorktreeIndex>> {
        let task = self.tasks.get_task(task_id)?;
        let path = PathBuf::from(
            task.workspace
                .clone()
                .ok_or_else(|| WorkspaceError::Conflict(format!("{task_id} has no workspace")))?,
        );
        if !path.is_dir() {
            return Err(WorkspaceError::Conflict(format!(
                "The workspace of {task_id} is gone"
            )));
        }
        self.index_of(&task, &path)
    }

    fn fresh_index(&self, task_id: &str, types: &str) -> WorkspaceResult<Arc<WorktreeIndex>> {
        if !self.symbols.is_on() {
            // An unknown task is still not found.
            self.tasks.get_task(task_id)?;
            return Err(WorkspaceError::Conflict("The code index is off".into()));
        }
        let worktree = self.index_for(task_id)?;
        worktree
            .ensure_fresh(&self.jobs, Some(types))
            .map_err(|error| {
                if !worktree.repo.is_detached() {
                    tell_index_failed(&self.bus, &worktree, &error);
                }
                WorkspaceError::Conflict(format!("Could not index: {error}"))
            })?;
        Ok(worktree)
    }

    /// Where a name is defined. Waits while the worktree builds or refreshes.
    pub fn symbol_definitions(
        &self,
        task_id: &str,
        query: &DefinitionQuery,
    ) -> WorkspaceResult<SymbolList> {
        let worktree = self.fresh_index(task_id, &query.types)?;
        let types = Types::parse(&query.types);
        let mut list = resolve::definitions(&worktree.snapshot(), query, &types);
        if query.with_line {
            with_lines(&worktree.path, &mut list);
        }
        Ok(list)
    }

    /// Where a name is used. Waits while the worktree builds or refreshes; a newer request of the
    /// same task stops this one.
    pub fn symbol_usages(&self, task_id: &str, query: &UsageQuery) -> WorkspaceResult<UsageList> {
        let worktree = self.fresh_index(task_id, &query.types)?;
        let number = self.symbols.next_usage_run(task_id);
        let stop = || !self.symbols.is_last_usage_run(task_id, number);
        usages(
            &worktree.path,
            &worktree.snapshot(),
            query,
            USAGE_TIME,
            &stop,
        )
    }

    /// The definitions whose name fuzzy-matches `query`.
    pub fn symbol_search(
        &self,
        task_id: &str,
        query: &str,
        types: &str,
    ) -> WorkspaceResult<SymbolList> {
        let worktree = self.fresh_index(task_id, types)?;
        Ok(resolve::search(&worktree.snapshot(), query))
    }

    /// How far the index is. Never waits and never starts a build.
    pub fn symbol_state(&self, task_id: &str) -> WorkspaceResult<IndexState> {
        if !self.symbols.is_on() {
            self.tasks.get_task(task_id)?;
            return Ok(IndexState {
                state: "off".into(),
                ..IndexState::default()
            });
        }
        Ok(self.index_for(task_id)?.state())
    }

    /// The worktrees are built one after another on a thread of their own, not the one `settle`
    /// waits for.
    fn build_in_background(&self, targets: Vec<Arc<WorktreeIndex>>) {
        if targets.is_empty() {
            return;
        }
        let (jobs, log, bus) = (
            Arc::clone(&self.jobs),
            Arc::clone(&self.log),
            Arc::clone(&self.bus),
        );
        let enabled = Arc::clone(&self.symbols.enabled);
        let spawned = std::thread::Builder::new()
            .name("symbols-build".into())
            .spawn(move || {
                let stopped = 'build: {
                    for worktree in targets {
                        // Turned off, or off and on again: this list is of the old indexes.
                        if !enabled.load(Ordering::SeqCst) || worktree.repo.is_detached() {
                            break 'build true;
                        }
                        if let Err(error) = worktree.ensure_fresh(&jobs, None) {
                            // Turned off during the build: not a failure.
                            if worktree.repo.is_detached() {
                                break 'build true;
                            }
                            log(&format!(
                                "Could not index {}: {error}",
                                worktree.path.display()
                            ));
                            tell_index_failed(&bus, &worktree, &error);
                        }
                    }
                    false
                };
                // The switch went off while this build held its indexes: they are freed only now.
                // Also when it went off during the last chunk, which ends the loop without a stop.
                if stopped || !enabled.load(Ordering::SeqCst) {
                    free_memory::give_back();
                }
            });
        drop(spawned);
    }

    /// A project is added: its main checkout is indexed, so its first task is ready at once.
    pub fn index_repo_main(&self, repo: &Repo) {
        if !self.symbols.background || !self.symbols.is_on() {
            return;
        }
        let index = self.symbols.repo(&self.data_dir, repo);
        let main = self.symbols.worktree(&index, Path::new(&repo.path));
        self.build_in_background(vec![main]);
    }

    /// A task's worktree is made.
    pub fn index_task(&self, task: &Task) {
        let Some(path) = task.workspace.as_deref().map(PathBuf::from) else {
            return;
        };
        if !self.symbols.background || !self.symbols.is_on() {
            return;
        }
        if let Ok(worktree) = self.index_of(task, &path) {
            self.build_in_background(vec![worktree]);
        }
    }

    /// The daemon starts: every project's main checkout, then every live worktree. The list is
    /// made on a thread of its own, so the daemon listens without waiting for the project and
    /// task lists (T-0438 B-E2).
    pub fn index_all(self: &Arc<Self>) {
        if !self.symbols.background || !self.symbols.is_on() {
            return;
        }
        let service = Arc::clone(self);
        let spawned = std::thread::Builder::new()
            .name("symbols-start".into())
            .spawn(move || service.build_in_background(service.index_targets()));
        drop(spawned);
    }

    /// The switch of Settings > Editor (T-0468). Off: the indexes leave the memory and their
    /// files stay. On: everything is built again, from the kept files. Same value: nothing.
    pub fn set_index_enabled(self: &Arc<Self>, on: bool) {
        match self.symbols.switch(&self.data_dir, on) {
            Ok(false) => return,
            Ok(true) => {}
            Err(error) => (self.log)(&error),
        }
        if on {
            self.index_all();
        } else {
            self.symbols.unload_all();
            free_memory::give_back();
        }
    }

    /// The app's custom extensions: every project remembers them. When a project had others,
    /// its worktrees are built again in the background, so the first lookup does not wait.
    /// While the index is off they are only remembered.
    pub fn set_symbol_types(self: &Arc<Self>, types: &str) {
        let mut changed = false;
        for repo in self.repos.list().unwrap_or_default() {
            let index = self.symbols.repo(&self.data_dir, &repo);
            if index.types() != types {
                index.remember_types(types);
                changed = true;
            }
        }
        if changed {
            self.index_all();
        }
    }

    /// The worktrees `index_all` builds.
    fn index_targets(&self) -> Vec<Arc<WorktreeIndex>> {
        let mut targets = Vec::new();
        for repo in self.repos.list().unwrap_or_default() {
            let index = self.symbols.repo(&self.data_dir, &repo);
            targets.push(self.symbols.worktree(&index, Path::new(&repo.path)));
        }
        for task in self.tasks.list_tasks(None).unwrap_or_default() {
            let Some(path) = task.workspace.as_deref().map(PathBuf::from) else {
                continue;
            };
            if task.state.is_finished() || !path.is_dir() {
                continue;
            }
            if let Ok(worktree) = self.index_of(&task, &path) {
                targets.push(worktree);
            }
        }
        targets
    }

    /// A removed project: its code index goes from memory and disk.
    pub fn forget_repo_index(&self, id: &str) {
        self.symbols.forget_repo(&self.data_dir, id);
    }

    /// A deleted task: its overlay goes.
    pub fn forget_index(&self, workspace: &str) {
        self.symbols.forget(Path::new(workspace));
    }

    /// The worktrees that hold a code index, for tests.
    pub fn indexed_worktrees(&self) -> usize {
        self.symbols.worktree_count()
    }
}
