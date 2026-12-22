//! When a phone is alerted: once per wait, after `WAIT_MS`. A wait that ends before that alerts
//! nobody, so a user at the desk is left alone and the Mac need not know who is there.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use natamux_core::js::parse_iso_millis;
use natamux_proto::tasks::task::{Task, TaskState};

use super::list::{group, listed};
use super::push_send::alert_phones;
use crate::http::server::AppState;
use crate::shared::event_bus::{DaemonMessage, EventBus};
use crate::shared::jobs::system_clock;
use crate::shared::scheduler::{Scheduler, TimerId};

const WAIT_MS: u64 = 3 * 60_000;

/// A wait that goes on. The same task at another stage is another wait.
struct Wait {
    stage: String,
    timer: Option<TimerId>,
}

struct Watch {
    waits: Mutex<HashMap<String, Wait>>,
    scheduler: Arc<Scheduler>,
    alert: Box<dyn Fn() + Send + Sync>,
}

/// The rows the phone lists under Needs you. A subtask that failed or is blocked shows under its
/// parent, whose agent is told.
fn waits(task: &Task) -> bool {
    let left_to_parent =
        task.parent_id.is_some() && matches!(task.state, TaskState::Failed | TaskState::Blocked);
    listed(task) && group(task.state) == "needs-you" && !left_to_parent
}

/// The time to the alert of a wait that began before the daemon started, None when it is over:
/// that wait had its alert.
fn time_left(task: &Task, now_ms: i64) -> Option<u64> {
    let since = parse_iso_millis(&task.updated_at)?;
    let waited = u64::try_from(now_ms - since).unwrap_or(0);
    WAIT_MS.checked_sub(waited).filter(|left| *left > 0)
}

impl Watch {
    fn end(&self, waits: &mut HashMap<String, Wait>, id: &str) {
        if let Some(timer) = waits.remove(id).and_then(|wait| wait.timer) {
            self.scheduler.cancel(timer);
        }
    }

    /// `delay`: the time to the alert when this is a new wait; None: it gets none.
    fn note(self: &Arc<Self>, task: &Task, delay: Option<u64>) {
        let mut held = self.waits.lock().unwrap_or_else(PoisonError::into_inner);
        let waiting = waits(task);
        let same = |wait: &Wait| wait.stage == task.stage;
        if waiting && held.get(&task.id).is_some_and(same) {
            return;
        }
        self.end(&mut held, &task.id);
        if !waiting {
            return;
        }
        let timer = delay.map(|delay| {
            let watch = Arc::clone(self);
            self.scheduler.after(delay, move || (watch.alert)())
        });
        let stage = task.stage.clone();
        held.insert(task.id.clone(), Wait { stage, timer });
    }
}

/// Calls `alert` once for each wait that lasts.
fn watch(
    bus: &EventBus,
    scheduler: &Arc<Scheduler>,
    alert: impl Fn() + Send + Sync + 'static,
) -> Arc<Watch> {
    let watch = Arc::new(Watch {
        waits: Mutex::default(),
        scheduler: Arc::clone(scheduler),
        alert: Box::new(alert),
    });
    let told = Arc::clone(&watch);
    bus.subscribe(move |message| match message {
        DaemonMessage::TaskCreated { task }
        | DaemonMessage::TaskUpdated { task, .. }
        | DaemonMessage::TaskChanged { task } => told.note(task, Some(WAIT_MS)),
        DaemonMessage::TaskDeleted { task_id } => {
            let mut held = told.waits.lock().unwrap_or_else(PoisonError::into_inner);
            told.end(&mut held, task_id);
        }
        _ => {}
    });
    watch
}

/// Alerts the phones of the daemon's tasks from now on. Called once, at the start.
pub(super) fn watch_tasks(state: &Arc<AppState>) {
    let phones = Arc::downgrade(state);
    let watch = watch(&state.bus, &state.scheduler, move || {
        if let Some(state) = phones.upgrade() {
            let timers = Arc::clone(&state.scheduler);
            timers.off_thread(move || alert_phones(&state));
        }
    });
    let now = system_clock()();
    let old = state
        .tasks
        .scan(|task| waits(task).then(|| task.clone()))
        .unwrap_or_default();
    for task in old {
        watch.note(&task, time_left(&task, now));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    fn task(id: &str, state: TaskState, stage: &str) -> Task {
        Task {
            id: id.into(),
            state,
            stage: stage.into(),
            workspace: Some("/w".into()),
            updated_at: "2026-12-23T10:00:00.000Z".into(),
            ..Task::default()
        }
    }

    struct Bench {
        bus: Arc<EventBus>,
        scheduler: Arc<Scheduler>,
        watch: Arc<Watch>,
        alerts: Arc<AtomicUsize>,
    }

    fn bench() -> Bench {
        let (bus, scheduler) = (EventBus::new(), Scheduler::manual());
        let alerts: Arc<AtomicUsize> = Arc::default();
        let count = Arc::clone(&alerts);
        let watch = watch(&bus, &scheduler, move || {
            count.fetch_add(1, Ordering::SeqCst);
        });
        Bench {
            bus,
            scheduler,
            watch,
            alerts,
        }
    }

    impl Bench {
        fn say(&self, task: Task) {
            let task = task.into();
            self.bus.publish(DaemonMessage::TaskChanged { task });
        }

        /// The alerts so far, `ms` later.
        fn after(&self, ms: u64) -> usize {
            self.scheduler.advance(ms);
            self.alerts.load(Ordering::SeqCst)
        }
    }

    #[test]
    fn one_alert_after_three_minutes_and_none_while_the_wait_goes_on() {
        let bench = bench();
        bench.say(task("T-1", TaskState::NeedsInput, "spec"));
        assert_eq!(bench.after(WAIT_MS - 1), 0);
        // Another change of the waiting task does not start the time again.
        bench.say(task("T-1", TaskState::Failed, "spec"));
        assert_eq!(bench.after(1), 1);
        bench.say(task("T-1", TaskState::NeedsInput, "spec"));
        assert_eq!(bench.after(10 * WAIT_MS), 1);
        // It worked in between, so this is a new wait.
        bench.say(task("T-1", TaskState::Running, "spec"));
        bench.say(task("T-1", TaskState::Review, "spec"));
        assert_eq!(bench.after(WAIT_MS), 2);
        // Approved, and the next stage waits at once.
        bench.say(task("T-1", TaskState::Review, "plan"));
        assert_eq!(bench.after(WAIT_MS), 3);
    }

    #[test]
    fn a_wait_that_ends_in_time_alerts_nobody() {
        let bench = bench();
        for state in [TaskState::Running, TaskState::Idle, TaskState::Done] {
            bench.say(task("T-1", TaskState::Review, "spec"));
            assert_eq!(bench.after(WAIT_MS - 1), 0);
            bench.say(task("T-1", state, "spec"));
            assert_eq!(bench.after(WAIT_MS), 0, "{state:?}");
        }
        bench.say(task("T-1", TaskState::Review, "spec"));
        let task_id = "T-1".to_string();
        bench.bus.publish(DaemonMessage::TaskDeleted { task_id });
        assert_eq!(bench.after(WAIT_MS), 0);
    }

    #[test]
    fn only_rows_under_needs_you_count() {
        assert!(waits(&task("T-1", TaskState::Blocked, "spec")));
        assert!(!waits(&task("T-1", TaskState::Running, "spec")));
        let backlog = Task {
            workspace: None,
            ..task("T-1", TaskState::NeedsInput, "spec")
        };
        assert!(!waits(&backlog));
        let subtask = |state| Task {
            parent_id: Some("T-1".into()),
            ..task("T-2", state, "spec")
        };
        assert!(waits(&subtask(TaskState::NeedsInput)));
        assert!(!waits(&subtask(TaskState::Failed)));
        assert!(!waits(&subtask(TaskState::Blocked)));
    }

    #[test]
    fn a_restart_goes_on_with_a_young_wait_and_does_not_repeat_an_old_one() {
        let waiting = task("T-1", TaskState::NeedsInput, "spec");
        let start = parse_iso_millis(&waiting.updated_at).unwrap();
        let limit = i64::try_from(WAIT_MS).unwrap();
        assert_eq!(time_left(&waiting, start + 60_000), Some(WAIT_MS - 60_000));
        assert_eq!(time_left(&waiting, start + limit), None);
        // A clock that went back.
        assert_eq!(time_left(&waiting, start - 5), Some(WAIT_MS));

        let bench = bench();
        bench.watch.note(&waiting, None);
        bench.say(waiting);
        assert_eq!(bench.after(WAIT_MS), 0);
    }
}
