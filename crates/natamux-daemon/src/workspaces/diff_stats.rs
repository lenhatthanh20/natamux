//! `diff-stats.ts`: the size of the work in each workspace, read again only for the workspaces
//! that changed.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Instant, SystemTime};

use natamux_git::diff_stat::read_diff_stat;
use natamux_git::exec::current_branch;
use natamux_git::graph::start_ref;
use natamux_proto::workspaces::workspace::DiffStat;

use crate::projects::repos::Repos;
use crate::shared::jobs::Clock;
use crate::shared::map_limit::map_limit;
use crate::shared::ttl_cache::TtlCache;
use crate::tasks::errors::TaskError;
use crate::tasks::service::TaskService;
use crate::tasks::store::WorkspaceRef;
use crate::workspaces::changes::GIT_READ_MS;
use crate::workspaces::errors::WorkspaceError;

const DIFF_STAT_READS: usize = 4;
/// The diff stat of a workspace is read again when the workspace may have changed (see `touch`). A
/// change that no hook, shell or commit here saw shows after this, or after a few of these when
/// it moved no git file (`DIFF_STATS_MAX_SKIPS`).
pub const DIFF_STATS_MAX_AGE_MS: i64 = 5 * 60_000;
/// How many ages in a row may end with no read because git did not move. An edit in another
/// editor moves no git file, so it shows after at most this many ages and one more.
pub const DIFF_STATS_MAX_SKIPS: u32 = 2;

/// The age is cut by a share that depends on the task id, so the stats of many tasks do not all
/// end on the same second. The age of a task is in (MAX / 2, MAX].
pub fn age_of(task_id: &str) -> i64 {
    let mut hasher = DefaultHasher::new();
    task_id.hash(&mut hasher);
    let share = hasher.finish() % (DIFF_STATS_MAX_AGE_MS.unsigned_abs() / 2);
    DIFF_STATS_MAX_AGE_MS - i64::try_from(share).unwrap_or(0)
}

/// Size and change time of a file: None when it is not there.
type Stamp = Option<(SystemTime, u64)>;

/// The index, HEAD and the branch file of a workspace, then HEAD, its branch file, `packed-refs`
/// and `FETCH_HEAD` of the repository: the base the stat is taken from comes from these. When
/// none moved, a read of the diff stat at the end of the age would likely give the same numbers,
/// so it is skipped.
type GitState = [Stamp; 7];

fn stamp(path: &Path) -> Stamp {
    let meta = fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// The git folder of a workspace (a `.git` file in a worktree) and the folder it shares.
fn git_dirs(workspace: &Path) -> Option<(PathBuf, PathBuf)> {
    let dot = workspace.join(".git");
    let dir = if dot.is_dir() {
        dot
    } else {
        let text = fs::read_to_string(&dot).ok()?;
        workspace.join(text.strip_prefix("gitdir:")?.trim())
    };
    let common = match fs::read_to_string(dir.join("commondir")) {
        Ok(text) => dir.join(text.trim()),
        Err(_) => dir.clone(),
    };
    Some((dir, common))
}

/// HEAD in `dir` and the branch file it names.
fn head_stamps(dir: &Path, common: &Path) -> Option<[Stamp; 2]> {
    let head = fs::read_to_string(dir.join("HEAD")).ok()?;
    let branch = head
        .strip_prefix("ref:")
        .map(|name| common.join(name.trim()));
    Some([
        stamp(&dir.join("HEAD")),
        branch.and_then(|path| stamp(&path)),
    ])
}

fn git_state(workspace: &Path) -> Option<GitState> {
    let (dir, common) = git_dirs(workspace)?;
    let [head, branch] = head_stamps(&dir, &common)?;
    let [base_head, base_branch] = head_stamps(&common, &common).unwrap_or([None, None]);
    Some([
        stamp(&dir.join("index")),
        head,
        branch,
        base_head,
        base_branch,
        stamp(&common.join("packed-refs")),
        stamp(&common.join("FETCH_HEAD")),
    ])
}

/// The diff stat of each task with a workspace, in the order of the task list.
pub type StatList = Vec<(String, DiffStat)>;

struct Known {
    stat: DiffStat,
    read_at: i64,
    round: u64,
    /// How long the read took: the next one waits 10 times that, whatever the age.
    took_ms: i64,
    git: Option<GitState>,
    /// The ages in a row that ended with no read (`DIFF_STATS_MAX_SKIPS`).
    skips: u32,
}

/// The last diff stat of each workspace, and the tasks whose workspace changed since.
#[derive(Default)]
struct State {
    stats: HashMap<String, Known>,
    dirty: HashSet<String>,
    round: u64,
}

/// Where a new workspace starts, per repository, read once per read of the diff stats. The inner
/// None: the repository is not known.
type Bases = Mutex<HashMap<Option<String>, Arc<OnceLock<Option<Option<String>>>>>>;

struct Inner {
    tasks: TaskService,
    repos: Arc<Repos>,
    now: Clock,
    state: Mutex<State>,
}

pub struct DiffStats {
    reads: TtlCache<StatList, String>,
    inner: Arc<Inner>,
}

impl DiffStats {
    pub fn new(tasks: TaskService, repos: Arc<Repos>, now: Clock) -> DiffStats {
        DiffStats {
            reads: TtlCache::new(GIT_READ_MS, Arc::clone(&now)),
            inner: Arc::new(Inner {
                tasks,
                repos,
                now,
                state: Mutex::default(),
            }),
        }
    }

    /// A workspace that git cannot read is left out.
    pub fn get(&self) -> Result<StatList, WorkspaceError> {
        let inner = Arc::clone(&self.inner);
        futures::executor::block_on(self.reads.get("", move || async move { inner.read() }))
            .map_err(|text| WorkspaceError::Task(TaskError::Failed(text)))
    }

    /// The workspace of the task may have changed.
    pub fn touch(&self, task_id: &str) {
        self.inner.lock().dirty.insert(task_id.to_string());
        // The stats of the other tasks still come from `state`: only this one runs git again.
        self.reads.forget(None);
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn read(&self) -> Result<StatList, String> {
        let with_workspace = self
            .tasks
            .workspace_list()
            .map_err(|error| error.to_string())?;
        let read_at = (self.now)();
        let round = {
            let mut state = self.lock();
            state.round += 1;
            state.round
        };
        let bases = Bases::default();
        // Two git commands per workspace: with many workspaces, all at once would load every core.
        let entries = map_limit(&with_workspace, DIFF_STAT_READS, |task| {
            Ok::<_, String>(
                self.read_one(task, &bases, read_at, round)
                    .map(|stat| (task.id.clone(), stat)),
            )
        })?;
        self.prune(&with_workspace);
        Ok(entries.into_iter().flatten().collect())
    }

    // Where a new workspace starts, so the commits the checkout did not pull do not count.
    fn base_of(&self, bases: &Bases, repo: Option<&str>) -> Option<Option<String>> {
        let once = {
            let mut known = bases
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            Arc::clone(known.entry(repo.map(str::to_string)).or_default())
        };
        once.get_or_init(|| {
            let dir = PathBuf::from(self.repos.path_of(repo).ok()?);
            Some(current_branch(&dir).map(|branch| start_ref(&dir, &branch).unwrap_or(branch)))
        })
        .clone()
    }

    fn read_one(
        &self,
        task: &WorkspaceRef,
        bases: &Bases,
        read_at: i64,
        round: u64,
    ) -> Option<DiffStat> {
        let workspace = task.workspace.as_str();
        let (was_dirty, before) = {
            let mut state = self.lock();
            let was_dirty = state.dirty.contains(&task.id);
            if let Some(known) = state.stats.get(&task.id)
                && !was_dirty
                && read_at - known.read_at < age_of(&task.id).max(known.took_ms.saturating_mul(10))
            {
                return Some(known.stat);
            }
            // Before the read: a change while git runs marks the task again.
            state.dirty.remove(&task.id);
            (was_dirty, state.stats.get(&task.id).map(|known| known.git))
        };
        // Read before git runs: a change while it runs makes the next read happen.
        let git = git_state(Path::new(workspace));
        if !was_dirty
            && git.is_some()
            && before == Some(git)
            && let Some(known) = self.lock().stats.get_mut(&task.id)
            && known.skips < DIFF_STATS_MAX_SKIPS
        {
            known.read_at = read_at;
            known.skips += 1;
            return Some(known.stat);
        }
        let started = Instant::now();
        let stat = self
            .base_of(bases, task.repo.as_deref())
            .and_then(|base| read_diff_stat(Path::new(workspace), base.as_deref()).ok());
        let took_ms = i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX);
        let mut state = self.lock();
        // A touch during a read starts another one. When that newer read ends first, the older one
        // must not put back its older stat.
        let newer = state
            .stats
            .get(&task.id)
            .is_some_and(|known| known.round > round);
        if !newer {
            match stat {
                Some(stat) => {
                    state.stats.insert(
                        task.id.clone(),
                        Known {
                            stat,
                            read_at,
                            round,
                            took_ms,
                            git,
                            skips: 0,
                        },
                    );
                }
                None => {
                    state.stats.remove(&task.id);
                }
            }
        }
        stat
    }

    /// A workspace that is gone keeps no stat.
    fn prune(&self, with_workspace: &[WorkspaceRef]) {
        let ids: HashSet<&str> = with_workspace.iter().map(|task| task.id.as_str()).collect();
        self.lock().stats.retain(|id, _| ids.contains(id.as_str()));
    }
}
