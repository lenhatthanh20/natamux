//! The tree reads the dashboard into a `Snapshot` for its rows. A draw that no input changed
//! (a motion tick, a resize step, a hover) reuses the last one. A new snapshot works out the texts
//! of a row again only when its task, its subtask count or an input of every row changed
//! (T-0438 B-S3): a task switch or an event of one task reads one or two rows, not all.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use natamux_proto::agents::activity::TaskActivity;
use natamux_proto::tasks::task::{Task, TaskState};

use crate::agents::agent_choices::custom_agents_set_count;
use crate::app::dashboard::Dashboard;
use crate::app::dashboard_data::{DashboardData, Part};
use crate::sidebar::sidebar_tree::SubtaskCount;
use crate::tasks::task_attention::Attention;

/// What the rows read from the dashboard besides the lines, taken once per frame.
pub(super) struct Snapshot {
    pub(super) current: Option<String>,
    pub(super) blurred: Vec<String>,
    /// Rows show the task id before the title (`sidebarIds`).
    pub(super) show_ids: bool,
    pub(super) seen: Vec<(String, TaskState)>,
    /// The background result of each task the user has seen (T-0390).
    pub(super) seen_results: Vec<(String, String)>,
    /// The clock and the limit for background work of the quiet checks (T-0390).
    pub(super) attention: Attention,
    /// The tooltip of each task's title, already masked for a blurred project.
    pub(super) tips: BTreeMap<String, String>,
    /// The short word on the right of each attention row.
    pub(super) labels: BTreeMap<String, String>,
    /// What each terminal's agent does: task id, then terminal name.
    pub(super) terminal_activity: BTreeMap<String, BTreeMap<String, String>>,
    pub(super) diff_stats: BTreeMap<String, natamux_proto::workspaces::workspace::DiffStat>,
    pub(super) waiting: BTreeMap<String, crate::sidebar::card_rules::Waiting>,
    /// "1/2": subtasks done, of all, by parent id.
    pub(super) subtasks: BTreeMap<String, String>,
    /// The open questions of the subtasks, by parent id.
    pub(super) questions: BTreeMap<String, usize>,
    pub(super) now_ms: i64,
    /// The tree has focus, so the row with the tab stop shows the focus ring.
    pub(super) focused: bool,
    pub(super) stop: Option<String>,
    /// What the row texts above were worked out from.
    pub(super) rows: RowsMemo,
}

/// The inputs that have no change signal to hook, compared on each draw. The open task and the
/// row with the tab stop are read at each draw instead (T-0438 B-S1).
#[derive(PartialEq)]
pub(super) struct SnapshotKey {
    pub(super) window_active: bool,
    pub(super) focused: bool,
}

#[derive(Default)]
pub(super) struct SnapshotMemo {
    /// Nothing signalled a change since the last build.
    fresh: bool,
    key: Option<SnapshotKey>,
    #[cfg(test)]
    pub(super) builds: usize,
}

impl SnapshotMemo {
    /// The dashboard parts the rows read, or the age clock, changed.
    pub(super) fn invalidate(&mut self) {
        self.fresh = false;
    }

    pub(super) fn is_fresh(&self, key: &SnapshotKey) -> bool {
        self.fresh && self.key.as_ref() == Some(key)
    }

    pub(super) fn built(&mut self, key: SnapshotKey) {
        self.fresh = true;
        self.key = Some(key);
        #[cfg(test)]
        {
            self.builds += 1;
        }
    }
}

/// What every row reads besides its own task and its agents' lines. A change of one of them reads
/// all rows again.
#[derive(PartialEq)]
pub(super) struct RowsKey {
    gens: [u64; 2],
    blurred: Vec<String>,
    show_ids: bool,
    background_ms: Option<i64>,
    /// Custom agents name the agent in a tooltip.
    agents: u64,
}

impl RowsKey {
    pub(super) fn of(dashboard: &Dashboard) -> RowsKey {
        let gens = dashboard.data.gens;
        let view = dashboard.view();
        RowsKey {
            gens: [gens.get(Part::Repos), gens.get(Part::Events)],
            blurred: view.blurred.clone(),
            show_ids: view.sidebar_ids,
            background_ms: dashboard.attention(0).background_ms,
            agents: custom_agents_set_count(),
        }
    }
}

/// The task and the subtask count a row's texts were worked out from. The task is kept, not its
/// address: a freed task's address can come back for another one.
struct RowStamp {
    task: Arc<Task>,
    pinned_row: bool,
    count: Option<SubtaskCount>,
    /// The lines of the task's agents: they change many times a second, mostly for other tasks.
    activity: Option<TaskActivity>,
}

pub(super) struct RowsMemo {
    key: RowsKey,
    stamps: HashMap<String, RowStamp>,
    /// The DiffStats generation `diff_stats` was copied at; no row text reads it.
    diff_gen: u64,
    /// The texts hold until the first age or quiet label changes by the clock; None: never.
    pub(super) valid_until: Option<i64>,
}

impl RowsMemo {
    pub(super) fn reusable(&self, key: &RowsKey, now: i64) -> bool {
        self.key == *key && self.valid_until.is_none_or(|until| now < until)
    }
}

impl Snapshot {
    pub(super) fn empty(dashboard: &Dashboard, key: RowsKey) -> Snapshot {
        let view = dashboard.view();
        Snapshot {
            current: None,
            blurred: view.blurred.clone(),
            show_ids: view.sidebar_ids,
            seen: Vec::new(),
            seen_results: Vec::new(),
            attention: Attention::default(),
            tips: BTreeMap::new(),
            labels: BTreeMap::new(),
            terminal_activity: BTreeMap::new(),
            diff_stats: dashboard.data.diff_stats.clone(),
            waiting: BTreeMap::new(),
            subtasks: BTreeMap::new(),
            questions: BTreeMap::new(),
            now_ms: 0,
            focused: false,
            stop: None,
            rows: RowsMemo {
                key,
                stamps: HashMap::new(),
                diff_gen: dashboard.data.gens.get(Part::DiffStats),
                valid_until: None,
            },
        }
    }

    /// The diff stats of the dashboard, copied again only when they changed.
    pub(super) fn follow_diff_stats(&mut self, data: &DashboardData) {
        let generation = data.gens.get(Part::DiffStats);
        if self.rows.diff_gen != generation {
            self.diff_stats = data.diff_stats.clone();
            self.rows.diff_gen = generation;
        }
    }

    /// The texts of one row, worked out again only when its stamp changed.
    pub(super) fn read_row(
        &mut self,
        data: &DashboardData,
        task: &Arc<Task>,
        pinned_row: bool,
        counts: &BTreeMap<&str, SubtaskCount>,
    ) {
        let count = counts.get(task.id.as_str()).copied();
        let activity = data.activity.get(&task.id);
        let same = self.rows.stamps.get(&task.id).is_some_and(|held| {
            Arc::ptr_eq(&held.task, task)
                && held.pinned_row == pinned_row
                && held.count == count
                && held.activity.as_ref() == activity
        });
        if same {
            return;
        }
        let id = &task.id;
        self.tips.remove(id);
        self.labels.remove(id);
        self.terminal_activity.remove(id);
        self.waiting.remove(id);
        self.subtasks.remove(id);
        let blurred = std::mem::take(&mut self.blurred);
        self.add_task(data, task, pinned_row, &blurred, counts);
        self.blurred = blurred;
        let stamp = RowStamp {
            task: Arc::clone(task),
            pinned_row,
            count,
            activity: activity.cloned(),
        };
        self.rows.stamps.insert(id.clone(), stamp);
    }
}
