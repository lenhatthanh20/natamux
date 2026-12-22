//! The user's command runs for a ring also when no notification shows: with Notify me off and the
//! window in front.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::{Duration, Instant};

use gpui::TestAppContext;
use natamux_client::DashboardEvent;
use natamux_proto::tasks::task::TaskState;
use serde_json::{Value, json};

use crate::app::view_state::ViewState;
use crate::app::window::flow_tests::{REVIEWED, root};

#[gpui::test]
fn the_command_runs_with_notify_me_off_and_the_window_active(cx: &mut TestAppContext) {
    let (_root, dashboard, cx) = root(cx);
    let file = std::env::temp_dir().join(format!("natamux-notify-ring-{}", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let view = ViewState {
        notify: false,
        notify_command: format!("cat >> '{}'", file.display()),
        ..ViewState::default()
    };
    dashboard.update(cx, |dashboard, cx| dashboard.use_view(view, cx));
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
    let until = Instant::now() + Duration::from_secs(10);
    let text = loop {
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        if text.ends_with('\n') || Instant::now() > until {
            break text;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let _ = std::fs::remove_file(&file);
    let event: Value = serde_json::from_str(&text).expect("one event");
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
