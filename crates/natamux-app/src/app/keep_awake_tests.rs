//! When the Mac is kept awake, and the process that does it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::SystemTime;

use gpui::TestAppContext;
use natamux_client::DashboardEvent;
use natamux_proto::agents::activity::AgentActivity;
use serde_json::json;

use super::*;
use crate::app::fake_daemon;
use crate::app::settings_rules::{SettingRow, SettingsPage, search};
use crate::app::test_views;

const NOW: &str = "2026-12-23T12:00:00.000Z";
const JUST_INSIDE: &str = "2026-12-23T10:00:01.000Z";
const TWO_HOURS_AGO: &str = "2026-12-23T10:00:00.000Z";

fn task(state: TaskState, updated_at: &str) -> Task {
    Task {
        id: "T-9000".into(),
        state,
        workspace: Some("/work/T-9000".into()),
        updated_at: updated_at.into(),
        ..Task::default()
    }
}

fn need(task: Task) -> Need {
    need_with(task, &BTreeMap::new())
}

fn need_with(task: Task, activity: &BTreeMap<String, TaskActivity>) -> Need {
    let at = Attention::from(parse_iso_ms(NOW).unwrap());
    need_of(&[task], activity, at)
}

/// The line of the agent in one terminal of a task.
fn line_of(task_id: &str, at: &str) -> BTreeMap<String, TaskActivity> {
    let line = AgentActivity {
        text: "Edit a.ts".into(),
        at: at.into(),
    };
    let lines = BTreeMap::from([("implement".to_string(), line)]);
    BTreeMap::from([(task_id.to_string(), lines)])
}

#[test]
fn an_agent_counts_as_working_until_two_hours_of_silence() {
    assert_eq!(need(task(TaskState::Running, NOW)), Need::Yes);
    // Long past the ten minutes of the quiet mark.
    assert_eq!(need(task(TaskState::Running, JUST_INSIDE)), Need::Yes);
    // Then it needs the user, as a stuck one.
    let silent = task(TaskState::Running, TWO_HOURS_AGO);
    assert_eq!(need(silent), Need::WhilePhoneOn);
    // Background work with no limit set needs nobody.
    let mut background = task(TaskState::Running, TWO_HOURS_AGO);
    background.background_since = Some(TWO_HOURS_AGO.into());
    assert_eq!(need(background), Need::No);
}

#[test]
fn a_running_stage_beside_one_that_waits_counts_as_working() {
    let mut group = task(TaskState::NeedsInput, NOW);
    group.lanes.insert("review".into(), "needs-input".into());
    assert_eq!(need(group.clone()), Need::WhilePhoneOn);
    group.lanes.insert("implement".into(), "running".into());
    assert_eq!(need(group), Need::Yes);
}

/// `updated_at` stands still while the task waits, however much the other agent does.
#[test]
fn the_line_of_its_agent_keeps_a_stage_beside_one_that_waits_working() {
    let mut group = task(TaskState::NeedsInput, TWO_HOURS_AGO);
    group.lanes.insert("review".into(), "needs-input".into());
    let working = line_of(&group.id, NOW);
    // No stage runs: the line of an agent that the user started is not enough.
    assert_eq!(need_with(group.clone(), &working), Need::WhilePhoneOn);

    group.lanes.insert("implement".into(), "running".into());
    assert_eq!(need_with(group.clone(), &working), Need::Yes);
    let silent = line_of(&group.id, TWO_HOURS_AGO);
    assert_eq!(need_with(group.clone(), &silent), Need::WhilePhoneOn);
    let other_task = line_of("T-9001", NOW);
    assert_eq!(need_with(group.clone(), &other_task), Need::WhilePhoneOn);
    assert_eq!(need(group), Need::WhilePhoneOn);
}

#[test]
fn only_a_task_that_needs_the_user_waits_for_the_phone() {
    for state in [
        TaskState::NeedsInput,
        TaskState::Review,
        TaskState::Failed,
        TaskState::Blocked,
    ] {
        assert_eq!(need(task(state, TWO_HOURS_AGO)), Need::WhilePhoneOn);
        // The phone does not list it.
        let mut no_workspace = task(state, TWO_HOURS_AGO);
        no_workspace.workspace = None;
        assert_eq!(need(no_workspace), Need::No);
    }
    for state in [
        TaskState::Draft,
        TaskState::Ready,
        TaskState::Idle,
        TaskState::Done,
        TaskState::Cancelled,
    ] {
        assert_eq!(need(task(state, NOW)), Need::No);
    }
    let none = need_of::<Task>(&[], &BTreeMap::new(), Attention::new(0, 0));
    assert_eq!(none, Need::No);
}

fn sleeper() -> Command {
    let mut command = Command::new("sleep");
    command.arg("60");
    command
}

fn pid(hold: &Hold) -> Option<u32> {
    hold.child.as_ref().map(Child::id)
}

#[test]
fn the_hold_keeps_one_process_and_starts_it_again_when_it_ended() {
    let mut hold = Hold::new(sleeper);
    hold.set(true);
    let first = pid(&hold);
    assert!(first.is_some());
    hold.set(true);
    assert_eq!(pid(&hold), first);

    let child = hold.child.as_mut().unwrap();
    child.kill().unwrap();
    child.wait().unwrap();
    hold.set(true);
    assert!(pid(&hold).is_some());
    assert_ne!(pid(&hold), first);

    hold.set(false);
    assert_eq!(pid(&hold), None);
}

/// macOS takes the arguments: with a wrong one `caffeinate` prints its usage and ends.
#[cfg(target_os = "macos")]
#[test]
fn caffeinate_stays_until_it_is_let_go() {
    let mut hold = Hold::new(caffeinate);
    hold.set(true);
    std::thread::sleep(Duration::from_millis(500));
    let ended = hold.child.as_mut().unwrap().try_wait().unwrap();
    assert_eq!(ended, None);
    hold.set(false);
}

/// The fake's running tasks are older than the lease and others wait, so only the phone page
/// counts until a task works.
#[gpui::test]
fn it_follows_the_phone_page_the_tasks_and_the_setting(cx: &mut TestAppContext) {
    test_views::init(cx);
    let fake = fake_daemon::shared();
    fake.use_security_fixture("personal");
    let source = Arc::new(Source::FakeDaemon);
    let dashboard = cx.new(|cx| Dashboard::new(Ok(source), Default::default(), cx));
    let awake = cx.new(|cx| KeepAwake::new(dashboard.clone(), Hold::new(sleeper), cx));
    cx.run_until_parked();
    let held = |cx: &mut TestAppContext| awake.read_with(cx, |awake, _| pid(&awake.hold).is_some());
    let recheck = |cx: &mut TestAppContext| {
        cx.executor().advance_clock(RECHECK);
        cx.run_until_parked();
    };
    assert!(!held(cx), "the phone page is off");

    fake.save_mobile(&json!({ "on": true })).unwrap();
    recheck(cx);
    assert!(held(cx), "the phone page is on and a task waits");

    // The switch works at once, both ways.
    dashboard.update(cx, |dashboard, cx| dashboard.toggle_keep_awake(cx));
    cx.run_until_parked();
    assert!(!held(cx), "the setting is off");
    dashboard.update(cx, |dashboard, cx| dashboard.toggle_keep_awake(cx));
    cx.run_until_parked();
    assert!(held(cx), "the setting is on again");

    fake.save_mobile(&json!({ "on": false })).unwrap();
    recheck(cx);
    assert!(!held(cx), "the phone page is off again");

    let now = natamux_core::js::iso_string(SystemTime::now());
    for (state, expected) in [(TaskState::Running, true), (TaskState::Done, false)] {
        let event = DashboardEvent::TaskChanged(Box::new(task(state, &now)));
        dashboard.update(cx, |dashboard, cx| dashboard.take_event(event, cx));
        cx.run_until_parked();
        assert_eq!(held(cx), expected, "{state:?}");
    }
}

#[test]
fn the_row_is_on_macos_only_in_a_group_of_its_own() {
    let row = SettingRow::KeepAwake;
    assert_eq!((row.page(), row.group()), (SettingsPage::General, "Power"));
    assert_eq!(row.label(), "Keep the Mac awake");
    assert_eq!(row.available(), cfg!(target_os = "macos"));
    for query in ["awake", "sleep", "battery"] {
        let found = search(query, &[]).unwrap_or_default();
        let shown = found.rows.contains(&row);
        assert_eq!(shown, cfg!(target_os = "macos"), "{query}");
    }
}
