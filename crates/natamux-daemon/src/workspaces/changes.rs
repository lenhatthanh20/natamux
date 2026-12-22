//! `workspace-changes.ts`: the files of a workspace: its changes, their diffs, its graph and the
//! files explorer. `WorkspaceChanges` holds the caches and the last rollback of each task; the
//! calls are in the `impl WorkspaceService` block below.
//!
//! A cached read is shared by every thread that asks while it runs (`TtlCache`); the threads wait
//! for it with `block_on`, the one that started it runs git.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::SystemTime;

use futures::executor::block_on;
use natamux_git::blame::read_blame;
use natamux_git::changes::list_changes;
use natamux_git::commit_push::snapshot_paths;
use natamux_git::exec::{GitError, current_branch};
use natamux_git::file_diff::{read_file_diff, read_file_image, read_inside};
use natamux_git::graph::{DEFAULT_LIMIT, graph_inputs, read_git_graph};
use natamux_git::rollback::{has_commit, restore_from_snapshot, rollback_files, rollback_paths};
use natamux_git::show::{is_hash, show_commit};
use natamux_git::tracked::list_files;
use natamux_proto::workspaces::changes::{
    BlameAnswer, ChangeStatus, CommitPatch, FileDiff, ImageSide, MAX_FILE_BYTES,
};
use natamux_proto::workspaces::files::{FileList, SavedFile, TreeEntry, WorkspaceFile};
use natamux_proto::workspaces::search::{ReplaceAnswer, ReplaceRequest, SearchAnswer, SearchQuery};
use natamux_proto::workspaces::workspace::{ChangeEntry, GitGraph};

use crate::shared::jobs::Clock;
use crate::shared::ttl_cache::TtlCache;
use crate::workspaces::errors::{WorkspaceError, WorkspaceResult};
use crate::workspaces::files::{
    list_folder, read_workspace_file, resolve_inside, write_workspace_file,
};
use crate::workspaces::kept_files::{KeptFiles, list_key};
use crate::workspaces::replace;
use crate::workspaces::search;
use crate::workspaces::service::WorkspaceService;

/// Dashboards ask for the changes, the graph and the diff stats on timers. Within this time they
/// share one read, so git runs less often. A change made through this service is seen at once.
pub const GIT_READ_MS: i64 = 5000;
/// Go to File and Find in Files see at most this many files of a worktree.
pub const MAX_FILE_NAMES: usize = 200_000;

/// What the undo of a rollback needs: the snapshot made just before it, and the paths it touched.
struct LastRollback {
    snapshot: String,
    paths: Vec<String>,
    files: usize,
}

/// A kept diff and what it was made from: the change entry, and the size and mtime of the file
/// in the worktree (None for a deleted file).
struct KeptDiff {
    change: ChangeEntry,
    stat: Option<(u64, Option<SystemTime>)>,
    diff: FileDiff,
}

/// A change list with its paths indexed. Readers share it: a lookup copies no list.
pub struct KeptChanges {
    pub entries: Vec<ChangeEntry>,
    by_path: HashMap<String, usize>,
}

impl KeptChanges {
    pub fn new(entries: Vec<ChangeEntry>) -> KeptChanges {
        let mut by_path = HashMap::with_capacity(entries.len());
        for (at, entry) in entries.iter().enumerate() {
            // The first entry of a path, as a search from the start finds it.
            by_path.entry(entry.path.clone()).or_insert(at);
        }
        KeptChanges { entries, by_path }
    }

    pub fn get(&self, path: &str) -> Option<&ChangeEntry> {
        self.by_path.get(path).and_then(|at| self.entries.get(*at))
    }
}

/// Per task, by path. Cleared when the task reads its change list again, so a diff is never
/// older than the list.
type DiffCache = Arc<Mutex<HashMap<String, HashMap<String, KeptDiff>>>>;

/// A graph and the hash of what it was read from (`graph_inputs`).
struct KeptGraph {
    inputs: u64,
    graph: GitGraph,
}

type KeptGraphs = Arc<Mutex<HashMap<String, KeptGraph>>>;

pub struct WorkspaceChanges {
    changes: TtlCache<Arc<KeptChanges>, GitError>,
    diffs: DiffCache,
    files: KeptFiles,
    graphs: TtlCache<GitGraph, GitError>,
    kept_graphs: KeptGraphs,
    /// Only the last rollback of each task can be undone. A daemon restart forgets it.
    rollbacks: Mutex<HashMap<String, LastRollback>>,
    /// The number of the last search of each task: an older search stops between two files.
    searches: Mutex<HashMap<String, u64>>,
}

impl WorkspaceChanges {
    pub fn new(now: Clock) -> WorkspaceChanges {
        WorkspaceChanges {
            changes: TtlCache::new(GIT_READ_MS, Arc::clone(&now)),
            diffs: DiffCache::default(),
            files: KeptFiles::new(Arc::clone(&now)),
            graphs: TtlCache::new(GIT_READ_MS, now),
            kept_graphs: KeptGraphs::default(),
            rollbacks: Mutex::default(),
            searches: Mutex::default(),
        }
    }

    fn next_search(&self, task_id: &str) -> u64 {
        let mut searches = lock(&self.searches);
        let number = searches.entry(task_id.to_string()).or_default();
        *number = number.wrapping_add(1);
        *number
    }

    fn is_last_search(&self, task_id: &str, number: u64) -> bool {
        lock(&self.searches).get(task_id) == Some(&number)
    }

    /// The workspace of the task may have changed.
    pub fn forget(&self, task_id: &str) {
        self.changes.forget(Some(task_id));
        self.graphs.forget(Some(task_id));
        lock(&self.diffs).remove(task_id);
        self.files.forget(task_id);
    }

    pub fn drop_rollback(&self, task_id: &str) {
        self.rollbacks().remove(task_id);
    }

    fn rollbacks(&self) -> MutexGuard<'_, HashMap<String, LastRollback>> {
        self.rollbacks
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl WorkspaceService {
    /// The files of the workspace that differ from its last commit, with the lines of each.
    /// `fresh` reads git now, and the answer replaces the kept one.
    pub fn changes(&self, task_id: &str, fresh: bool) -> WorkspaceResult<Vec<ChangeEntry>> {
        Ok(self.change_list(task_id, fresh)?.entries.clone())
    }

    /// `changes`, shared: no copy of the list.
    pub fn change_list(&self, task_id: &str, fresh: bool) -> WorkspaceResult<Arc<KeptChanges>> {
        let workspace = self.workspace_of(task_id)?;
        if fresh {
            self.reads.changes.forget(Some(task_id));
        }
        let diffs = Arc::clone(&self.reads.diffs);
        let key = task_id.to_string();
        let read = self.reads.changes.get(task_id, move || async move {
            let list = list_changes(&workspace, true);
            // After the read, so a diff kept from before it is never shown beside this list.
            lock(&diffs).remove(&key);
            list.map(|list| Arc::new(KeptChanges::new(list)))
        });
        Ok(block_on(read)?)
    }

    /// Only a file that is in the list of changes can be read: this is what keeps the request
    /// from reaching any other file.
    pub fn file_diff(&self, task_id: &str, path: &str) -> WorkspaceResult<FileDiff> {
        let workspace = self.workspace_of(task_id)?;
        let change = self.changed_file(task_id, path)?;
        // A file that cannot be found (or a link out) is not kept: the read below answers it.
        let stat = if change.status == ChangeStatus::Deleted {
            Some(None)
        } else {
            match read_inside(&workspace, &change.path) {
                Ok(Some(file)) => Some(Some((file.size, file.mtime))),
                _ => None,
            }
        };
        if let Some(stat) = stat {
            let kept = lock(&self.reads.diffs);
            if let Some(kept) = kept.get(task_id).and_then(|files| files.get(path))
                && kept.change == change
                && kept.stat == stat
            {
                return Ok(kept.diff.clone());
            }
        }
        let diff = read_file_diff(&workspace, &change)?;
        if let Some(stat) = stat {
            lock(&self.reads.diffs)
                .entry(task_id.to_string())
                .or_default()
                .insert(
                    path.to_string(),
                    KeptDiff {
                        change,
                        stat,
                        diff: diff.clone(),
                    },
                );
        }
        Ok(diff)
    }

    /// One side of a changed image, with the same guard as `file_diff`: the MIME type and the
    /// bytes.
    pub fn file_image(
        &self,
        task_id: &str,
        path: &str,
        side: ImageSide,
    ) -> WorkspaceResult<(String, Vec<u8>)> {
        let workspace = self.workspace_of(task_id)?;
        let change = self.changed_file(task_id, path)?;
        Ok(read_file_image(&workspace, &change, side)?)
    }

    /// Who last changed each line. `Modified`: the file in the worktree, with the explorer's path
    /// guards. `Original`: a changed file at the last commit, from its old path when renamed.
    pub fn blame(
        &self,
        task_id: &str,
        path: &str,
        side: ImageSide,
    ) -> WorkspaceResult<BlameAnswer> {
        let workspace = self.workspace_of(task_id)?;
        let mut answer = match side {
            ImageSide::Modified => {
                let file = resolve_inside(&workspace, path)?;
                if !file.is_file {
                    return Err(WorkspaceError::NotA {
                        path: path.to_string(),
                        kind: "file",
                    });
                }
                if file.size > MAX_FILE_BYTES {
                    return Err(WorkspaceError::TooLarge(path.to_string()));
                }
                read_blame(&workspace, path, false)?
            }
            ImageSide::Original => {
                let change = self.changed_file(task_id, path)?;
                let from = change.original_path.as_deref().unwrap_or(&change.path);
                read_blame(&workspace, from, true)?
            }
        };
        answer.path = path.to_string();
        Ok(answer)
    }

    /// The files explorer: one folder, one file, and a save by hand.
    pub fn tree(&self, task_id: &str, path: &str) -> WorkspaceResult<Vec<TreeEntry>> {
        list_folder(&self.workspace_of(task_id)?, path)
    }

    /// Open a file by name: every file of the worktree git tracks or would add. Kept while the
    /// index file and HEAD stay and no touch came (`kept_files`).
    pub fn file_names(&self, task_id: &str) -> WorkspaceResult<Arc<FileList>> {
        let workspace = self.workspace_of(task_id)?;
        let epoch = self.reads.files.epoch();
        let key = list_key(&workspace);
        if let Some(key) = &key
            && let Some(kept) = self.reads.files.get(task_id, key)
        {
            return Ok(kept);
        }
        let (files, truncated) = list_files(&workspace, MAX_FILE_NAMES)?;
        let list = Arc::new(FileList { files, truncated });
        // A list read while git wrote the index may be from before or after it: not kept.
        if let Some(key) = key
            && list_key(&workspace).as_ref() == Some(&key)
        {
            self.reads
                .files
                .keep(task_id, key, Arc::clone(&list), epoch);
        }
        Ok(list)
    }

    pub fn read_file(&self, task_id: &str, path: &str) -> WorkspaceResult<WorkspaceFile> {
        read_workspace_file(&self.workspace_of(task_id)?, path)
    }

    pub fn write_file(
        &self,
        task_id: &str,
        path: &str,
        text: &str,
        version: &str,
    ) -> WorkspaceResult<SavedFile> {
        let saved = write_workspace_file(&self.workspace_of(task_id)?, path, text, version)?;
        self.touch(task_id);
        Ok(saved)
    }

    /// Search in files. A newer search of the same task stops this one between two files.
    pub fn search(&self, task_id: &str, query: &SearchQuery) -> WorkspaceResult<SearchAnswer> {
        let workspace = self.workspace_of(task_id)?;
        let number = self.reads.next_search(task_id);
        let stop = || !self.reads.is_last_search(task_id, number);
        search::search(&workspace, query, MAX_FILE_NAMES, &stop)
    }

    /// Replace in files: one touch for the whole request, and only when a file was written.
    pub fn replace(
        &self,
        task_id: &str,
        request: &ReplaceRequest,
    ) -> WorkspaceResult<ReplaceAnswer> {
        let answer = replace::replace(&self.workspace_of(task_id)?, request);
        if answer.files.iter().any(|file| file.replaced > 0) {
            self.touch(task_id);
        }
        Ok(answer)
    }

    /// Puts changed files back as they are in the last commit; a new file is deleted. Only files
    /// in the list of changes can be named. A snapshot of those files comes first, for the undo.
    /// Answers how many files it rolled back.
    pub fn rollback(&self, task_id: &str, paths: &[String]) -> WorkspaceResult<usize> {
        self.exclusive(task_id, "Rolling back files", || {
            let workspace = self.workspace_of(task_id)?;
            if !has_commit(&workspace) {
                return Err(WorkspaceError::Conflict(
                    "There is no commit to roll back to.".into(),
                ));
            }
            // Without line counts (one git call), and only the picked files in the snapshot: a
            // rollback must not take longer in a large worktree.
            let changes = KeptChanges::new(list_changes(&workspace, false)?);
            let entries = rollback_entries(&changes, paths)?;
            let touched = rollback_paths(&entries);
            let snapshot = snapshot_paths(&workspace, "Natamux rollback", &touched)?;
            // Kept before the files change, so a rollback that stops halfway can be undone too.
            self.reads.rollbacks().insert(
                task_id.to_string(),
                LastRollback {
                    snapshot,
                    paths: touched,
                    files: entries.len(),
                },
            );
            let rolled = rollback_files(&workspace, &entries);
            self.touch(task_id);
            rolled?;
            Ok(entries.len())
        })
    }

    /// Brings back the files of the last rollback as they were just before it. Answers how many.
    pub fn undo_rollback(&self, task_id: &str) -> WorkspaceResult<usize> {
        self.exclusive(task_id, "Undoing rollback", || {
            let workspace = self.workspace_of(task_id)?;
            let last = self.reads.rollbacks().remove(task_id);
            let Some(last) = last else {
                return Err(WorkspaceError::Conflict("Nothing to undo.".into()));
            };
            let restored = restore_from_snapshot(&workspace, &last.snapshot, &last.paths);
            self.touch(task_id);
            restored?;
            Ok(last.files)
        })
    }

    /// The history of the task branch next to the branch that the main checkout is on. `fresh` as
    /// for `changes`.
    pub fn graph(&self, task_id: &str, fresh: bool) -> WorkspaceResult<GitGraph> {
        let workspace = self.workspace_of(task_id)?;
        let repo_dir = self.repo_dir_of(self.tasks.get_task(task_id)?.repo.as_deref())?;
        if fresh {
            self.reads.graphs.forget(Some(task_id));
        }
        let kept = Arc::clone(&self.reads.kept_graphs);
        let key = task_id.to_string();
        let read = self.reads.graphs.get(task_id, move || async move {
            read_graph(&kept, &key, &workspace, &repo_dir, fresh)
        });
        Ok(block_on(read)?)
    }

    /// What one commit of the graph changed.
    pub fn commit_patch(&self, task_id: &str, hash: &str) -> WorkspaceResult<CommitPatch> {
        let workspace = self.workspace_of(task_id)?;
        if !is_hash(hash) {
            return Err(WorkspaceError::BadRequest("Not a commit hash".into()));
        }
        Ok(show_commit(&workspace, hash)?)
    }

    pub(crate) fn drop_rollback(&self, task_id: &str) {
        self.reads.drop_rollback(task_id);
    }

    // The kept list first: the dashboard asks for the changes and a diff at the same moment. A file
    // that changed after that list was read gets one fresh read.
    fn changed_file(&self, task_id: &str, path: &str) -> WorkspaceResult<ChangeEntry> {
        let kept = self.change_list(task_id, false)?;
        if let Some(change) = kept.get(path) {
            return Ok(change.clone());
        }
        let fresh = self.change_list(task_id, true)?;
        let change = fresh.get(path).cloned();
        change.ok_or_else(|| WorkspaceError::NotChanged(path.to_string()))
    }
}

// A touch forgets the shared read, but most touches are file edits that move no ref: the kept
// graph is used again while the inputs of the graph are the same, and git runs only when one
// moved. `fresh` always runs git.
fn read_graph(
    kept: &KeptGraphs,
    key: &str,
    workspace: &Path,
    repo_dir: &Path,
    fresh: bool,
) -> Result<GitGraph, GitError> {
    let base = current_branch(repo_dir);
    let inputs = graph_inputs(workspace, base.as_deref());
    if !fresh
        && let Some(inputs) = inputs
        && let Some(graph) = lock(kept)
            .get(key)
            .filter(|graph| graph.inputs == inputs)
            .map(|graph| graph.graph.clone())
    {
        return Ok(graph);
    }
    let read = read_git_graph(workspace, base.as_deref(), DEFAULT_LIMIT);
    // A ref that moved while git read may not be in the graph, so that graph is not kept.
    let after = graph_inputs(workspace, base.as_deref());
    let mut kept = lock(kept);
    match (&read, inputs) {
        (Ok(graph), Some(inputs)) if after == Some(inputs) => {
            kept.insert(
                key.to_string(),
                KeptGraph {
                    inputs,
                    graph: graph.clone(),
                },
            );
        }
        _ => {
            kept.remove(key);
        }
    }
    read
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

// The entries to roll back, each path once, in the order given.
fn rollback_entries(changes: &KeptChanges, paths: &[String]) -> WorkspaceResult<Vec<ChangeEntry>> {
    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    for path in paths {
        if !seen.insert(path) {
            continue;
        }
        let entry = changes
            .get(path)
            .ok_or_else(|| WorkspaceError::NotChanged(path.clone()))?;
        if entry.status == ChangeStatus::Conflict {
            return Err(WorkspaceError::Conflict(format!(
                "{path} has a conflict. Resolve it first"
            )));
        }
        entries.push(entry.clone());
    }
    Ok(entries)
}
