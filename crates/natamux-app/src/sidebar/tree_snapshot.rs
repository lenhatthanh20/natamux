//! The snapshot the tree's rows read (`snapshot_memo.rs`), taken from the dashboard and the
//! tree's model.

use ui::prelude::*;

use crate::sidebar::sidebar_tree::subtask_counts;
use crate::sidebar::snapshot_memo::{RowsKey, Snapshot};
use crate::sidebar::tree_model::{Line, TaskLook};
use crate::sidebar::workspace_tree::{WorkspaceTree, now_ms};
use crate::tasks::subtask_rules::question_counts;

impl WorkspaceTree {
    /// The snapshot for the next draw: the last one with the rows that changed read again, or a
    /// new one when an input of every row changed.
    pub(super) fn snapshot(&mut self, window: &Window, cx: &App) -> Snapshot {
        self.build_model(cx);
        let old = self.shown.take();
        let dashboard = self.dashboard.read(cx);
        let data = &dashboard.data;
        let view = dashboard.view();
        let now = now_ms();
        let key = RowsKey::of(dashboard);
        let mut snapshot = match old {
            Some(old) if old.rows.reusable(&key, now) => old,
            _ => Snapshot::empty(dashboard, key),
        };
        snapshot.current = dashboard.open_task.clone();
        snapshot.follow_diff_stats(data);
        if snapshot.seen != view.seen {
            snapshot.seen = view.seen.clone();
        }
        if snapshot.seen_results != view.seen_results {
            snapshot.seen_results = view.seen_results.clone();
        }
        snapshot.attention = dashboard.attention(now);
        snapshot.now_ms = now;
        snapshot.focused = self.focus.contains_focused(window, cx);
        // Outside the row memo: a question changes the subtask, and the parent's card counts it.
        let questions = question_counts(&data.tasks);
        if snapshot.questions != questions {
            // The count adds a line to a closed card, and its list line stays equal.
            self.list.remeasure_items(0..self.list.item_count());
            snapshot.questions = questions;
        }
        let counts = subtask_counts(&data.tasks);
        let Some(model) = self.model.as_ref() else {
            return snapshot;
        };
        for line in &model.lines {
            let Line::Task {
                task,
                pinned_row,
                look,
                ..
            } = line
            else {
                continue;
            };
            snapshot.read_row(data, task, *pinned_row, &counts);
            if let TaskLook::Open { children, .. } = look {
                for child in children {
                    snapshot.read_row(data, child, false, &counts);
                }
            }
        }
        let wait = model.next_label_change_ms(snapshot.attention);
        snapshot.rows.valid_until = wait.map(|wait| now.saturating_add(wait));
        snapshot
    }
}
