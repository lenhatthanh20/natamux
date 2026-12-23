//! The turns that a restart cut off. The agent comes back on its session and waits at its prompt,
//! so its lane must not look at work: the owner is asked, and **Resume** tells the agent to go on.
//! Nothing is typed without that click, because a turn that a person stopped with Esc can look the
//! same: a Claude Code before 2.1.335, and some other agents, send no hook for it.

use natamux_proto::events::task_event::{RECORD_ONLY_EVENT_TYPES, StoredEvent, TaskEvent};
use natamux_proto::stages::schema::{Stage, Step};
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_stages::actions::{INTERRUPTED, KEEPS_TURN, lane_state};
use natamux_stages::ci::stages_waiting_for_ci;
use serde_json::{Value, json};

use crate::agents::lane_report::RESUME_FAILED;
use crate::agents::notices::HOLD_MS;
use crate::stages::ci_approval::pending_approval;
use crate::stages::errors::StageResult;
use crate::stages::run::StageRun;

/// What Resume tells an agent whose turn a restart cut.
pub const CUT_PROMPT: &str = "Natamux restarted and cut your turn. Check whether your last action \
                              completed, then go on.";
/// The same for an agent that waited for its background work: that work ended with the restart.
pub const LOST_WORK_PROMPT: &str = "Natamux restarted, and the background work you waited for is \
                                    gone. Check what it finished, start it again if you still \
                                    need it, then go on.";

/// The last thing the stage's agent did. Only the agent's own events count: a CI result, an edit,
/// a restart's launch or a resume by a person leave it there.
pub(super) fn last_act<'a>(events: &'a [StoredEvent], stage_id: &str) -> Option<&'a TaskEvent> {
    let accepted = events.iter().rev().filter(|stored| stored.accepted);
    accepted.map(|stored| &stored.event).find(|event| {
        event.source == "agent"
            && !of_other_stage(event, stage_id)
            && !KEEPS_TURN.contains(&event.kind.as_str())
    })
}

fn of_other_stage(event: &TaskEvent, stage_id: &str) -> bool {
    let stage = event.payload.get("stage").and_then(Value::as_str);
    stage.is_some_and(|stage| stage != stage_id)
}

impl StageRun {
    /// The agent of a lane came back on its session after a restart. When the lane was at work,
    /// its turn or its background work is lost, and the owner is asked.
    pub(super) fn tell_cut(&self, task: &Task, step: &Step, stage: &Stage) {
        if lane_state(task, step, &stage.id) != TaskState::Running {
            return;
        }
        let events = self.events(&task.id);
        // The agent is done: the stage waits for CI, or for the approval of its push.
        if stages_waiting_for_ci(&events).contains(&stage.id)
            || pending_approval(&events, &stage.id).is_some()
        {
            return;
        }
        // `background_since` is of the whole task: in a group, the other lane may be the one
        // that waited.
        let lost_work = task.background_since.is_some()
            && last_act(&events, &stage.id).is_some_and(|event| event.kind == "agent.waiting");
        let message = if lost_work {
            "Natamux restarted, and the background work this agent waited for is gone. Resume the \
             stage to let the agent go on"
        } else {
            "Natamux restarted and cut this agent's turn. Resume the stage to let the agent check \
             its last action and go on"
        };
        let facts = json!({ "background": lost_work.then_some(true) });
        self.tell_lane(task, stage, INTERRUPTED, facts, message);
    }

    /// What Resume tells the agent of a stage that waits since a restart cut its turn. None: the
    /// stage waited for something else, or went on since.
    pub(super) fn cut_prompt(&self, task_id: &str, stage_id: &str) -> Option<&'static str> {
        let mut resumed = false;
        for stored in self.events(task_id).iter().rev() {
            let event = &stored.event;
            if !stored.accepted || of_other_stage(event, stage_id) {
                continue;
            }
            let kind = event.kind.as_str();
            if kind == INTERRUPTED {
                let lost_work = event.payload.contains_key("background");
                return Some(if lost_work {
                    LOST_WORK_PROMPT
                } else {
                    CUT_PROMPT
                });
            }
            // The Resume this is about.
            if !resumed && kind == "agent.resumed" && event.source != "agent" {
                resumed = true;
                continue;
            }
            let reason = event.payload.get("reason").and_then(Value::as_str);
            let its_question = kind == "agent.asked" && reason == Some(INTERRUPTED);
            let went_on = !its_question && !RECORD_ONLY_EVENT_TYPES.contains(&kind);
            // The session is gone: Resume starts the agent again as after any failed restart.
            if went_on || kind == RESUME_FAILED {
                return None;
            }
        }
        None
    }

    /// Types the prompt to the agent that came back. An agent that still loads loses keys, and a
    /// paste would join the owner's unsent text, so the prompt waits for both, and everything is
    /// looked at again then. `clicked_at` is the time of the Resume on the terminals' clock.
    pub(super) fn go_on_after_cut(
        &self,
        task_id: &str,
        stage_id: &str,
        terminal: &str,
        clicked_at: u64,
    ) -> StageResult<()> {
        let Some(prompt) = self.cut_prompt(task_id, stage_id) else {
            return Ok(());
        };
        let terminals = &self.options.terminals;
        // The owner sent the agent a line of their own. No event tells it: the prompt hook of a
        // stage that is running already logs nothing.
        if terminals.entered_since(task_id, terminal, clicked_at)
            || !self.agent_runs(task_id, terminal)
        {
            return Ok(());
        }
        let scheduler = terminals.scheduler();
        let held = terminals.has_draft(task_id, terminal)
            || terminals.typed_within(task_id, terminal, HOLD_MS);
        let hold = held.then(|| scheduler.now().saturating_add(HOLD_MS));
        let Some(try_at) = terminals.ready_at(task_id, terminal).or(hold) else {
            terminals.paste(task_id, prompt, terminal)?;
            return Ok(());
        };
        let run = self.weak();
        let [task_id, stage_id, terminal] = [task_id, stage_id, terminal].map(str::to_string);
        scheduler.after(try_at.saturating_sub(scheduler.now()), move || {
            let Some(run) = run.upgrade() else {
                return;
            };
            // The checks may run `ps`, which must not hold the timers.
            run.background(move |run| {
                let told = run.go_on_after_cut(&task_id, &stage_id, &terminal, clicked_at);
                if let Err(error) = told {
                    eprintln!("Could not tell the agent of {task_id} to go on: {error}");
                }
            });
        });
        Ok(())
    }
}
