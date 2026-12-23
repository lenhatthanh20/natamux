//! The user's command runs for a ring also when no notification shows: with Notify me off and the
//! window in front.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gpui::{Entity, TestAppContext, VisualTestContext};
use natamux_client::DashboardEvent;
use natamux_proto::tasks::task::{PullRequestStatus, Task, TaskState};
use serde_json::{Value, json};

use crate::app::dashboard::Dashboard;
use crate::app::fake_daemon;
use crate::app::view_state::ViewState;
use crate::app::window::flow_tests::{REVIEWED, root};

/// The dashboard of a window with Notify me off and a command that writes what it reads to a new
/// file.
fn with_command<'a>(
    name: &str,
    cx: &'a mut TestAppContext,
) -> (Entity<Dashboard>, PathBuf, &'a mut VisualTestContext) {
    let (_root, dashboard, cx) = root(cx);
    let file = std::env::temp_dir().join(format!("natamux-{name}-{}", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let view = ViewState {
        notify: false,
        notify_command: format!("cat >> '{}'", file.display()),
        ..ViewState::default()
    };
    dashboard.update(cx, |dashboard, cx| dashboard.use_view(view, cx));
    (dashboard, file, cx)
}

/// The task works, then waits for the user.
fn ring(dashboard: &Entity<Dashboard>, cx: &mut VisualTestContext) {
    for state in [TaskState::Running, TaskState::NeedsInput] {
        let task = dashboard.read_with(cx, |dashboard, _| dashboard.data.task(REVIEWED).cloned());
        let mut task = task.expect("the fake has the task");
        task.state = state;
        task.stage = "spec".into();
        task.lanes.clear();
        let event = DashboardEvent::TaskChanged(Box::new(task));
        dashboard.update(cx, |dashboard, cx| dashboard.take_event(event, cx));
        cx.run_until_parked();
    }
}

/// The task in review, with a pull request on commit `head`.
fn in_review(
    dashboard: &Entity<Dashboard>,
    (checks, mergeable, head): (&str, &str, &str),
    cx: &mut VisualTestContext,
) -> Task {
    let task = dashboard.read_with(cx, |dashboard, _| dashboard.data.task(REVIEWED).cloned());
    let mut task = task.expect("the fake has the task");
    task.state = TaskState::Review;
    task.lanes.clear();
    task.pr = Some("https://github.com/o/r/pull/12".into());
    task.pr_status = Some(PullRequestStatus {
        state: "open".into(),
        checks: checks.into(),
        mergeable: Some(mergeable.into()),
        head: Some(head.into()),
        ..PullRequestStatus::default()
    });
    task
}

fn take(dashboard: &Entity<Dashboard>, task: Task, cx: &mut VisualTestContext) {
    let event = DashboardEvent::TaskChanged(Box::new(task));
    dashboard.update(cx, |dashboard, cx| dashboard.take_event(event, cx));
    cx.run_until_parked();
}

/// What the command wrote, once it wrote a line. The file goes.
fn written(file: &Path) -> String {
    let until = Instant::now() + Duration::from_secs(10);
    let text = loop {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        if text.ends_with('\n') || Instant::now() > until {
            break text;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let _ = std::fs::remove_file(file);
    text
}

#[gpui::test]
fn the_command_runs_with_notify_me_off_and_the_window_active(cx: &mut TestAppContext) {
    let (dashboard, file, cx) = with_command("notify-ring", cx);
    ring(&dashboard, cx);
    let event: Value = serde_json::from_str(&written(&file)).expect("one event");
    assert_eq!(
        event,
        json!({
            "task": REVIEWED,
            "state": "needs-input",
            "stage": "spec",
            "reason": "Needs your input at Spec",
        })
    );
}

/// Regression: a failed `GET /security` counted as "not Strict", and nothing read it again.
#[gpui::test]
fn the_command_waits_until_the_security_settings_are_read(cx: &mut TestAppContext) {
    fake_daemon::shared().fail_next("security");
    let (dashboard, file, cx) = with_command("notify-unread", cx);
    let off = |cx: &mut VisualTestContext| {
        dashboard.read_with(cx, |dashboard, _| dashboard.notify_command_off())
    };
    assert!(off(cx), "nobody knows yet that the mode is not Strict");
    ring(&dashboard, cx);

    cx.executor().advance_clock(Duration::from_secs(5));
    cx.run_until_parked();
    assert!(!off(cx), "the read was not tried again");
    ring(&dashboard, cx);
    // Two lines are no JSON value: the first ring ran nothing.
    let _: Value = serde_json::from_str(&written(&file)).expect("one event");

    // The mode changed, and the read of it fails: what was read before is old.
    fake_daemon::shared().fail_next("security");
    dashboard.update(cx, |dashboard, cx| dashboard.read_security(cx));
    cx.run_until_parked();
    assert!(off(cx), "an old answer still counts");
}

/// Regression: the answer of a click can come before its event. The event then changes nothing,
/// and the ring was lost.
#[gpui::test]
fn the_event_of_an_answer_that_came_first_still_rings_once(cx: &mut TestAppContext) {
    let (dashboard, file, cx) = with_command("notify-answer-first", cx);
    let green = in_review(&dashboard, ("passing", "mergeable", "a"), cx);
    take(&dashboard, green, cx);

    let red = in_review(&dashboard, ("failing", "mergeable", "a"), cx);
    let answer = red.clone();
    dashboard.update(cx, |dashboard, _| dashboard.data.merge_task(answer));
    take(&dashboard, red.clone(), cx);
    let event: Value = serde_json::from_str(&written(&file)).expect("one event");
    assert_eq!(event["reason"], "Pull request #12: checks fail");

    // The same event again tells nothing new; the next commit rings again.
    take(&dashboard, red, cx);
    let conflicts = in_review(&dashboard, ("passing", "conflicting", "b"), cx);
    take(&dashboard, conflicts, cx);
    let event: Value = serde_json::from_str(&written(&file)).expect("one event");
    assert_eq!(event["reason"], "Pull request #12: conflicts");
}
