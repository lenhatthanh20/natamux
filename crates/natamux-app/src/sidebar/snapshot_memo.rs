//! The tree reads the dashboard into a `Snapshot` for its rows. A draw that no input changed
//! (a motion tick, a resize step, a hover) reuses the last one.

use std::collections::BTreeMap;

use natamux_proto::tasks::task::TaskState;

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
    pub(super) now_ms: i64,
    /// The tree has focus, so the row with the tab stop shows the focus ring.
    pub(super) focused: bool,
    pub(super) stop: Option<String>,
}

/// The inputs that have no change signal to hook, compared on each draw.
#[derive(PartialEq)]
pub(super) struct SnapshotKey {
    pub(super) window_active: bool,
    pub(super) focused: bool,
    pub(super) current: Option<String>,
    pub(super) active: Option<String>,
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
