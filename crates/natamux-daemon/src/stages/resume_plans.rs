//! A stage that a plan limit stopped resumes once the limit resets, when a person planned that with
//! a click (`natamux_proto::events::resume_plan`). The plan is a line of the task's log, checked
//! once a minute against the wall clock, so a restart or a sleeping computer only makes it late.

use natamux_core::js::parse_iso_millis;
use natamux_proto::events::resume_plan::{PlanLimit, RESUME_SET_EVENT, plan_limit};
use natamux_proto::events::task_event::{StoredEvent, TaskEvent};
use natamux_proto::stages::schema::Stage;
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_stages::actions::{lane_state, run_by_agent};
use serde_json::{Value, json};

use crate::stages::errors::{StageResult, action};
use crate::stages::run::StageRun;
use crate::stages::shells::is_shell;
use crate::terminals::service_typing::HOLD_MS;

const CHECK_MS: u64 = 60_000;

/// The clocks of the computer and of the plan differ a little. An agent that goes on by itself at
/// the reset also gets this long to do so: its hook ends the plan.
const AFTER_RESET_MS: i64 = 2 * 60_000;

/// How long an unsent text holds the plan. Not for good: a digit that picked a line of the agent's
/// own limit menu looks like one too.
const DRAFT_HOLD_MS: u64 = 10 * 60_000;

fn limit_of<'a>(events: &'a [StoredEvent], stage: &str) -> Option<PlanLimit<'a>> {
    let newest_first = events.iter().rev().filter(|stored| stored.accepted);
    plan_limit(newest_first.map(|stored| &stored.event), stage)
}

impl StageRun {
    /// What the runner does once the daemon is up.
    pub fn after_daemon_start(&self) {
        self.resume_agents();
        self.watch_resume_plans();
    }

    fn watch_resume_plans(&self) {
        let run = self.weak();
        let scheduler = self.options.terminals.scheduler();
        scheduler.after(CHECK_MS, move || {
            let Some(run) = run.upgrade() else {
                return;
            };
            run.watch_resume_plans();
            // It reads logs and may run `ps`, which must not hold the timers.
            run.background(|run| run.resume_planned());
        });
    }

    /// The stages of the current step that failed and that an agent works on.
    fn failed_stages(&self, task: &Task) -> Vec<Stage> {
        if task.state.is_finished() || task.workspace.is_none() {
            return Vec::new();
        }
        let Ok(step) = self.step_of(task) else {
            return Vec::new();
        };
        let mut stages: Vec<Stage> = step.stages().into_iter().cloned().collect();
        stages.retain(|stage| {
            run_by_agent(stage) && lane_state(task, &step, &stage.id) == TaskState::Failed
        });
        stages
    }

    /// A person plans the resume of a stage after its plan limit resets, or cancels that. Refused
    /// when no reset time is known, or when it is over: then there is Start agent.
    pub fn set_resume_plan(&self, task_id: &str, stage_id: &str, on: bool) -> StageResult<Task> {
        let task = self.task(task_id)?;
        let mut stages = self.failed_stages(&task).into_iter();
        let events = self.events(task_id);
        let limit = stages
            .find(|stage| stage.id == stage_id)
            .and_then(|_| limit_of(&events, stage_id));
        if on == limit.is_some_and(|limit| limit.planned) {
            return Ok(task);
        }
        let resets_at = limit.and_then(|limit| parse_iso_millis(limit.resets_at));
        if on && resets_at.is_none_or(|at| at <= self.now()) {
            return Err(action(format!(
                "{task_id} has no {stage_id} stage that waits for a plan limit to reset"
            )));
        }
        let payload = json!({ "stage": stage_id, "on": on });
        let tasks = &self.options.tasks;
        let task = tasks.record_event(task_id, RESUME_SET_EVENT, payload, "human");
        self.options.bus.deliver_all();
        Ok(task?)
    }

    /// Resumes a planned stage whose limit has reset. One per check, the lowest task id first: many
    /// agents that start at the same second would hit the new limit together.
    pub fn resume_planned(&self) {
        let mut tasks = self.all_tasks();
        tasks.sort_by(|a, b| a.id.cmp(&b.id));
        for task in &tasks {
            // The start would fail, and that ends the plan.
            if self.is_removing(&task.id) {
                continue;
            }
            for stage in self.failed_stages(task) {
                if !self.is_due(task, &stage.id) || !self.has_free_slot(task) {
                    continue;
                }
                let payload = json!({ "stage": stage.id, "planned": true });
                match self.apply_system(&task.id, "agent.resumed", payload) {
                    Ok(applied) if applied.accepted => return,
                    // The stage went on in the meantime.
                    Ok(_) => {}
                    Err(error) => eprintln!("Could not resume {} as planned: {error}", task.id),
                }
            }
        }
    }

    /// The planned resume of the stage is due, and the owner does not use its terminal.
    fn is_due(&self, task: &Task, stage_id: &str) -> bool {
        let events = self.events(&task.id);
        let limit = limit_of(&events, stage_id).filter(|limit| limit.planned);
        let resets_at = limit.and_then(|limit| parse_iso_millis(limit.resets_at));
        if resets_at.is_none_or(|at| self.now() < at.saturating_add(AFTER_RESET_MS)) {
            return false;
        }
        let Ok(terminal) = self.terminal_of(task, stage_id) else {
            return false;
        };
        let terminals = &self.options.terminals;
        let hold = if terminals.has_draft(&task.id, &terminal) {
            DRAFT_HOLD_MS
        } else {
            HOLD_MS
        };
        !terminals.typed_within(&task.id, &terminal, hold) && !self.other_program(task, &terminal)
    }

    /// A program that is no agent runs in the terminal, such as an editor with unsaved work. The
    /// resume would end it, or type the launch line into it.
    fn other_program(&self, task: &Task, terminal: &str) -> bool {
        let program = self.options.terminals.foreground(&task.id, terminal);
        program.is_some_and(|program| !is_shell(&program))
            && self.agent_in(&task.id, terminal).is_none()
    }

    /// Before a planned resume, the agent that still runs ends, and starts again on its session. At
    /// a plan limit it can show a menu, where a pasted prompt could pick a paid choice. A shell
    /// with unsent text ends too: the launch line would run that text as a command. False for a
    /// resume that a person asks for now.
    pub(super) fn end_for_plan(&self, task_id: &str, terminal: &str, event: &TaskEvent) -> bool {
        let planned =
            event.source == "system" && event.payload.get("planned") == Some(&Value::Bool(true));
        let has_draft = || self.options.terminals.has_draft(task_id, terminal);
        if planned && (self.agent_runs_now(task_id, terminal) || has_draft()) {
            self.close_shell_now(task_id, terminal);
        }
        planned
    }
}
