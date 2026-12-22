//! The notices of a subtask that may be stalled (docs/design-delegation.md, section 3.9): it
//! ended its turn without `natamux done`, waits at a review gate, or is quiet for long. A guess,
//! so each is off by default, says that it is not confirmed, and comes once per stretch.

use std::collections::HashSet;

use natamux_core::js::parse_iso_millis;
use natamux_proto::events::task_event::{RECORD_ONLY_EVENT_TYPES, StoredEvent};
use natamux_proto::stages::capabilities::stage_name_of_id;
use natamux_proto::stages::position::step_to_run;
use natamux_proto::stages::schema::{StageKind, Step};
use natamux_proto::tasks::task::{Task, TaskState};
use serde_json::Value;

use crate::actions::lane_state;
use crate::ci::stages_waiting_for_ci;
use crate::data_frame::data_frame;
use crate::notice_delivery::Lines;
use crate::notice_pieces::cut;
use crate::notices::{Owed, Piece, open_questions};

/// Background or scheduled work holds a notice for at most this long.
const HOLD_MINUTES: u64 = 60;

/// What the project of a subtask wants to hear. None and false: off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StallSettings {
    pub idle_minutes: Option<u64>,
    pub quiet_minutes: Option<u64>,
    pub review: bool,
}

impl StallSettings {
    pub fn any(self) -> bool {
        self.idle_minutes.is_some() || self.quiet_minutes.is_some() || self.review
    }
}

/// The time of the event log, and the length of one minute.
#[derive(Clone, Copy, Debug)]
pub struct StallClock {
    pub now_ms: i64,
    pub minute_ms: u64,
}

impl StallClock {
    /// The whole minutes since an ISO time; 0 for one that cannot be read.
    fn minutes_since(self, at: &str) -> u64 {
        let since = parse_iso_millis(at).map_or(0, |at| self.now_ms.saturating_sub(at));
        u64::try_from(since).unwrap_or(0) / self.minute_ms.max(1)
    }
}

/// Adds the stalled subtasks to what `owed_for_parent` found, each once per stretch. The stretch a
/// parent was told about stays in the pair until the subtask moves on.
pub fn add_stalls(
    owed: &mut Owed,
    parent_events: &[StoredEvent],
    subtasks: &[(Task, Vec<StoredEvent>)],
    clock: StallClock,
    settings: &dyn Fn(&Task) -> StallSettings,
) {
    let lines = Lines::of(parent_events);
    for (task, events) in subtasks {
        let turn = turn_of(events);
        let mut stalled = lines.stall_told(&task.id, turn).then_some(turn);
        if stalled.is_none()
            && let Some(text) = stall_text(task, events, clock, settings(task))
        {
            stalled = Some(turn);
            owed.notices.push(Piece {
                id: task.id.clone(),
                text,
                order: turn,
            });
        }
        if let Some(pair) = owed.pairs.get_mut(&task.id) {
            pair.stalled = stalled;
        }
    }
}

/// The newest accepted event that moves the task. `agent.waiting` is left out: the turn goes on
/// when the background work ends, so it must not arm the notice again.
fn turn_event(events: &[StoredEvent]) -> Option<&StoredEvent> {
    events.iter().rev().find(|stored| {
        let kind = stored.event.kind.as_str();
        stored.accepted && kind != "agent.waiting" && !RECORD_ONLY_EVENT_TYPES.contains(&kind)
    })
}

fn turn_of(events: &[StoredEvent]) -> u64 {
    turn_event(events).map_or(0, |stored| stored.seq)
}

fn stall_text(
    task: &Task,
    events: &[StoredEvent],
    clock: StallClock,
    settings: StallSettings,
) -> Option<String> {
    let id = &task.id;
    let stage = stage_name_of_id(&task.stage);
    match task.state {
        TaskState::Idle => {
            let minutes = idle_minutes(events, clock, settings.idle_minutes?)?;
            let line = turn_event(events).and_then(|stored| stored.event.last_message());
            let said = line.map_or(String::new(), |line| {
                let quote = data_frame(id, &cut(line));
                format!(" Last line: {quote}.")
            });
            Some(format!(
                "Subtask {id} ended its turn {minutes} min ago at {stage} without natamux done \
                 (not confirmed as stalled).{said} Run natamux task show {id}, then tell it what \
                 to do with natamux task tell {id} \"<text>\"."
            ))
        }
        TaskState::Review if settings.review => Some(format!(
            "Subtask {id} waits for the owner's review at {stage}; its result is not confirmed. \
             Only the owner can approve it. Run natamux task show {id}."
        )),
        TaskState::Running => {
            let minutes = quiet_minutes(task, events, clock, settings.quiet_minutes?)?;
            Some(format!(
                "Subtask {id} is quiet for {minutes} min at {stage} (not confirmed as stuck). Run \
                 natamux task show {id}. It reads natamux task tell {id} \"<text>\" at its next \
                 idle."
            ))
        }
        _ => None,
    }
}

/// How long ago the agent ended its turn, once that is `after` minutes or more. A subtask that
/// waits for an answer of this parent is not stalled, and one with a scheduled prompt goes on by
/// itself.
fn idle_minutes(events: &[StoredEvent], clock: StallClock, after: u64) -> Option<u64> {
    let finished = turn_event(events).filter(|stored| stored.event.kind == "agent.finished")?;
    if !open_questions(events).is_empty() {
        return None;
    }
    let scheduled = finished.event.payload.get("scheduled");
    let goes_on = scheduled
        .and_then(Value::as_array)
        .is_some_and(|prompts| !prompts.is_empty());
    let after = if goes_on {
        after.max(HOLD_MINUTES)
    } else {
        after
    };
    let minutes = clock.minutes_since(&finished.event.at);
    (minutes >= after).then_some(minutes)
}

/// How long a running subtask shows no sign of life, once that is `after` minutes or more. The
/// daemon moves `updated_at` on each hook and output. A CI check prints nothing, and tells its own
/// end.
fn quiet_minutes(
    task: &Task,
    events: &[StoredEvent],
    clock: StallClock,
    after: u64,
) -> Option<u64> {
    let minutes = clock.minutes_since(&task.updated_at);
    let background = task.background_since.as_deref();
    let held = background.is_some_and(|since| clock.minutes_since(since) < HOLD_MINUTES);
    let stalled = minutes >= after && !held && stages_waiting_for_ci(events).is_empty();
    stalled.then_some(minutes)
}

/// Whether a command stage of the subtask runs now. Its command tells its own end, and may print
/// nothing, or in a terminal that is not watched, for long.
pub fn runs_command(task: &Task, steps: &[Step]) -> bool {
    step_to_run(steps, &task.stage).is_some_and(|step| {
        step.stages().into_iter().any(|stage| {
            stage.kind == StageKind::Testing
                && stage.command.is_some()
                && lane_state(task, &step, &stage.id) == TaskState::Running
        })
    })
}

/// The parents of the open subtasks whose project wants a stall notice.
pub fn parents_to_check(
    tasks: &[Task],
    settings: &dyn Fn(&Task) -> StallSettings,
) -> HashSet<String> {
    let may_stall = |state: TaskState| {
        matches!(
            state,
            TaskState::Idle | TaskState::Review | TaskState::Running
        )
    };
    tasks
        .iter()
        .filter(|task| may_stall(task.state))
        .filter_map(|task| {
            let parent = task.parent_id.clone()?;
            settings(task).any().then_some(parent)
        })
        .collect()
}

#[cfg(test)]
#[path = "notice_stalls_tests.rs"]
mod tests;
