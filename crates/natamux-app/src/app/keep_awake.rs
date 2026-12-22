//! Keeps the Mac awake (Settings > General, on by default): the app holds a `caffeinate` process
//! while an agent works, or while the phone page is on and a task needs the user. macOS only.
//! A Mac that goes to idle sleep stops every agent, and its phone page does not answer.

use std::borrow::Borrow;
use std::collections::BTreeMap;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use gpui::{Entity, Subscription, Task as Job};
use natamux_proto::agents::activity::TaskActivity;
use natamux_proto::tasks::task::{Task, TaskState};
use ui::prelude::*;

use super::app_log;
use super::clock::now_ms;
use super::dashboard::Dashboard;
use super::dashboard_data::{Part, Seen};
use super::source::Source;
use crate::tasks::task_attention::{Attention, is_quiet};
use crate::tasks::task_changes::task_of;
use crate::tasks::task_rules::needs_me;
use crate::tasks::task_time::parse_iso_ms;

/// An agent with no sign of life for this long no longer counts as working. Not the ten minutes
/// of the quiet mark: one long silent command must not let the Mac sleep.
const LEASE_MS: i64 = 2 * 60 * 60 * 1000;

/// The lease ends by the clock alone, and the daemon has no event for its phone page.
const RECHECK: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Need {
    No,
    /// A task needs the user: awake only while the phone page runs.
    WhilePhoneOn,
    Yes,
}

fn need_of<T: Borrow<Task>>(
    tasks: &[T],
    activity: &BTreeMap<String, TaskActivity>,
    at: Attention,
) -> Need {
    let works = |task: &Task| works(task, activity.get(&task.id), at);
    if tasks.iter().map(task_of).any(works) {
        Need::Yes
    } else if tasks.iter().map(task_of).any(|task| waits(task, at)) {
        Need::WhilePhoneOn
    } else {
        Need::No
    }
}

fn works(task: &Task, activity: Option<&TaskActivity>, at: Attention) -> bool {
    // A stage beside it that waits hides a running one in the state of the task.
    let running = task.state == TaskState::Running
        || task
            .lanes
            .values()
            .any(|lane| lane.as_str() == Some(TaskState::Running.name()));
    // The daemon moves `updated_at` for a sign of life only while the task itself is Running, so
    // the lines of the agents tell it for a stage beside one that waits.
    let mut signs = activity
        .into_iter()
        .flat_map(BTreeMap::values)
        .map(|line| line.at.as_str())
        .chain([task.updated_at.as_str()])
        .filter_map(parse_iso_ms);
    running && signs.any(|seen| at.now_ms - seen < LEASE_MS)
}

/// The phone lists only tasks with a workspace.
fn waits(task: &Task, at: Attention) -> bool {
    task.workspace.is_some() && (needs_me(task.state) || is_quiet(task, at))
}

/// Holds off idle sleep, not the sleep of a closed lid. It ends with the app (`-w`), also after
/// a crash.
fn caffeinate() -> Command {
    let mut command = Command::new("/usr/bin/caffeinate");
    command
        .args(["-i", "-w"])
        .arg(std::process::id().to_string());
    command
}

/// The process that keeps the Mac awake, while there is one.
struct Hold {
    command: fn() -> Command,
    child: Option<Child>,
}

impl Hold {
    fn new(command: fn() -> Command) -> Hold {
        Hold {
            command,
            child: None,
        }
    }

    fn set(&mut self, on: bool) {
        if !on {
            if let Some(mut child) = self.child.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
            return;
        }
        // Someone else may have ended it.
        let alive = self
            .child
            .as_mut()
            .is_some_and(|child| matches!(child.try_wait(), Ok(None)));
        if !alive {
            self.child = (self.command)()
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .inspect_err(|error| app_log::write(&format!("keep awake failed: {error}")))
                .ok();
        }
    }
}

pub struct KeepAwake {
    dashboard: Entity<Dashboard>,
    need: Need,
    hold: Hold,
    /// The last `GET /mobile`; a new one drops it.
    _phone: Option<Job<()>>,
    _follow: Subscription,
    _recheck: Job<()>,
}

impl KeepAwake {
    /// None on other systems, and for the fake data, which has no agent.
    pub fn start(dashboard: &Entity<Dashboard>, cx: &mut App) -> Option<Entity<KeepAwake>> {
        let fake = dashboard
            .read(cx)
            .source()
            .is_some_and(|source| matches!(**source, Source::FakeDaemon));
        if fake || !cfg!(target_os = "macos") {
            return None;
        }
        let dashboard = dashboard.clone();
        Some(cx.new(|cx| KeepAwake::new(dashboard, Hold::new(caffeinate), cx)))
    }

    fn new(dashboard: Entity<Dashboard>, hold: Hold, cx: &mut Context<Self>) -> Self {
        let mut seen = Seen::default();
        let follow = Dashboard::observe(&dashboard, cx, move |awake: &mut Self, dashboard, cx| {
            let gens = dashboard.read(cx).data.gens;
            if !seen.take(&gens).any_exact(&[Part::Tasks, Part::View]) {
                return;
            }
            let need = awake.need_now(cx);
            if need != awake.need {
                awake.apply(need, cx);
            }
        });
        let recheck = cx.spawn(async move |awake, cx| {
            loop {
                let checked = awake.update(cx, |awake, cx| {
                    let need = awake.need_now(cx);
                    awake.apply(need, cx);
                });
                if checked.is_err() {
                    break;
                }
                cx.background_executor().timer(RECHECK).await;
            }
        });
        KeepAwake {
            dashboard,
            need: Need::No,
            hold,
            _phone: None,
            _follow: follow,
            _recheck: recheck,
        }
    }

    fn need_now(&self, cx: &App) -> Need {
        let dashboard = self.dashboard.read(cx);
        if !dashboard.view().keep_awake {
            return Need::No;
        }
        let data = &dashboard.data;
        let at = dashboard.attention(now_ms());
        need_of(&data.tasks, &data.activity, at)
    }

    fn apply(&mut self, need: Need, cx: &mut Context<Self>) {
        self.need = need;
        match need {
            Need::No => self.hold.set(false),
            Need::Yes => self.hold.set(true),
            Need::WhilePhoneOn => self.ask_phone(cx),
        }
    }

    /// The hold stays as it is until the answer. No answer: the phone gets none either.
    fn ask_phone(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.dashboard.read(cx).source().cloned() else {
            self.hold.set(false);
            return;
        };
        let answer = source.mobile();
        self._phone = Some(cx.spawn(async move |awake, cx| {
            let on = answer.await.is_ok_and(|status| status.running);
            awake
                .update(cx, |awake, _| {
                    // A task may have started, or the setting changed, since the question.
                    if awake.need == Need::WhilePhoneOn {
                        awake.hold.set(on);
                    }
                })
                .ok();
        }));
    }
}

// The tests hold a `sleep`, which Windows does not have.
#[cfg(all(test, unix))]
#[path = "keep_awake_tests.rs"]
mod tests;
