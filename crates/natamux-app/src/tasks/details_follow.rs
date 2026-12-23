//! How the panel follows the dashboard. Root caches the panel, so a change of what it reads draws
//! it again from here.

use gpui::{Entity, Subscription};
use natamux_proto::agents::activity::{TaskUsage, latest_line};
use natamux_proto::projects::repo::GitHubFailure;
use natamux_proto::workspaces::workspace::DiffStat;
use ui::prelude::*;

use super::DetailsPanel;
use crate::app::dashboard::Dashboard;
use crate::app::dashboard_data::{Part, Seen};
use crate::app::view_rules::DetailsView;
use crate::tasks::details_rules::github_failure;
use crate::tasks::tries_rules::{tries_of, try_group};
use crate::workspaces::workspace_view::WorkspaceView;

/// What the view shown reads of the parts that change while agents work. They change many times
/// a second, mostly for other tasks or for what the view shown does not read.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Slices {
    usage: Option<TaskUsage>,
    /// The newest line: all that Progress shows of the activity.
    activity: Option<String>,
    /// The diff stats of the task's tries, for the Tries section of Details.
    tries: Vec<(String, Option<DiffStat>)>,
    /// For the Pull request section of Details.
    github: Option<GitHubFailure>,
}

/// Usage shows on Details and Progress, activity on Progress, the tries' stats and the failed
/// GitHub check on Details. The other views read none of them.
pub(super) fn slices_of(dashboard: &Dashboard) -> Slices {
    let Some(task) = dashboard.details_task() else {
        return Slices::default();
    };
    let view = dashboard.details_view_now();
    let (details, progress) = (view == DetailsView::Details, view == DetailsView::Progress);
    let data = &dashboard.data;
    let usage = data.usage.get(&task.id).filter(|_| details || progress);
    let activity = data.activity.get(&task.id).filter(|_| progress);
    let tries = match try_group(task).filter(|_| details) {
        Some(group) => tries_of(group, &data.tasks)
            .into_iter()
            .map(|each| (each.id.clone(), data.diff_stats.get(&each.id).copied()))
            .collect(),
        None => Vec::new(),
    };
    let github = github_failure(task, &data.github_failures).filter(|_| details);
    Slices {
        usage: usage.cloned(),
        activity: activity.and_then(latest_line).map(str::to_owned),
        tries,
        github: github.cloned(),
    }
}

impl DetailsPanel {
    /// The panel draws the Changes list itself, not as a child view, so what the Changes view
    /// reads alone (an error, the comments, the viewed marks) draws only main without this.
    pub(super) fn follow_changes(
        workspace: &Entity<WorkspaceView>,
        cx: &mut Context<Self>,
    ) -> Subscription {
        let changes = workspace.read(cx).changes_view().clone();
        cx.observe(&changes, |panel, _, cx| {
            if panel.view(cx) == DetailsView::Changes {
                cx.notify();
            }
        })
    }

    /// The task shown follows the open or the selected task (View, Tasks).
    pub(super) fn follow_dashboard(
        dashboard: &Entity<Dashboard>,
        cx: &mut Context<Self>,
    ) -> Subscription {
        let mut seen = Seen::default();
        let mut last = Slices::default();
        Dashboard::observe(dashboard, cx, move |panel, dashboard, cx| {
            let gens = dashboard.read(cx).data.gens;
            let changed = seen.take(&gens);
            let moved = changed.any(&[Part::Tasks, Part::View]);
            if moved {
                panel.sync(cx);
            }
            let parts = [
                Part::Tasks,
                Part::View,
                Part::Usage,
                Part::Activity,
                Part::DiffStats,
                Part::GitHub,
            ];
            if !changed.any(&parts) {
                return;
            }
            // Kept on every change, also while the view hides them: a draw reads the newest.
            let now = slices_of(dashboard.read(cx));
            let read_changed = now != last;
            last = now;
            if moved || read_changed {
                cx.notify();
            }
        })
    }
}
