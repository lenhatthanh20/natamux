//! `agents.maxRunningAgents`: a new stage waits while that many agents work. Counted are the
//! stages at work of all tasks, not the idle agents: a parent that ended its turn to wait for its
//! subtasks must not hold the slot that they need.

use std::collections::{BTreeSet, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

use natamux_proto::events::task_event::TaskEvent;
use natamux_proto::stages::schema::{Stage, StageKind};
use natamux_proto::tasks::slot_wait::AGENT_SLOT;
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_stages::actions::{lane_state, run_by_agent, send_back_reason};
use serde_json::{Value, json};

use crate::stages::errors::StageResult;
use crate::stages::run::{StageRun, key};
use crate::stages::runner::payload_text;
use crate::workspaces::setup_script::WORKSPACE_WARNING_EVENT;

#[derive(Default)]
struct SlotState {
    /// The stages that take a slot and are not `running` yet.
    starting: HashSet<String>,
    /// Goes up when `starting` loses one, so a count of the lanes read before is not used.
    ended: u64,
    /// Tasks whose start found no slot and still runs.
    parked: HashSet<String>,
    /// Tasks that wait for a slot. The lowest id starts first.
    waiting: BTreeSet<String>,
    /// Tasks whose start found no slot since `forget_slot_wait`.
    refused: HashSet<String>,
}

#[derive(Default)]
pub(super) struct Slots(Mutex<SlotState>);

impl Slots {
    fn lock(&self) -> MutexGuard<'_, SlotState> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Whether the agent of a `slot_wait` was picked for that stage, so it goes before its own.
fn is_of_stage(wait: &TaskEvent) -> bool {
    wait.payload.get("picked") == Some(&Value::Bool(true))
}

/// The slot of a stage that starts. After `stage.started` the stage counts as a lane at work.
pub(super) struct Slot<'a> {
    run: &'a StageRun,
    key: String,
}

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        {
            let mut slots = self.run.slots.lock();
            slots.starting.remove(&self.key);
            slots.ended += 1;
        }
        // The agent may not have started.
        self.run.start_waiting_for_slot();
    }
}

impl StageRun {
    /// Takes a slot for the agent of a new stage. None: the stage waits for one, and its log says
    /// so, with what its next try needs: the agent a person picked (`chosen`), whether that was for
    /// this very stage, and the reason of a send back. A stage that goes on after a resume never
    /// waits.
    pub(super) fn take_slot(
        &self,
        task: &Task,
        stage: &Stage,
        chosen: Option<&str>,
        cause: Option<&TaskEvent>,
    ) -> StageResult<Option<Slot<'_>>> {
        let resumed = cause.is_some_and(|cause| cause.kind == "agent.resumed");
        let limit = self.settings(task).agents.running_agents_limit();
        let limit = limit.filter(|_| !resumed);
        let lane = key(&task.id, &stage.id);
        let (working, limit) = loop {
            let ended = self.slots.lock().ended;
            let mut lanes = limit.map_or_else(HashSet::new, |_| self.lanes_at_work());
            let mut slots = self.slots.lock();
            if slots.ended != ended {
                continue;
            }
            lanes.extend(slots.starting.iter().cloned());
            lanes.remove(&lane);
            match limit.filter(|limit| lanes.len() >= *limit) {
                Some(limit) => {
                    slots.parked.insert(task.id.clone());
                    slots.refused.insert(task.id.clone());
                    break (lanes.len(), limit);
                }
                None => {
                    slots.starting.insert(lane.clone());
                    let slot = Slot {
                        run: self,
                        key: lane,
                    };
                    return Ok(Some(slot));
                }
            }
        };
        self.make_ready(task, stage)?;
        let name = key(&task.id, &stage.id);
        let of_stage = self.state().chosen_agents.contains_key(&name);
        // The task's agent goes without saying, but not when it takes the place of the stage's own.
        let picked = chosen.filter(|agent| of_stage || task.agent.as_deref() != Some(*agent));
        let reason = send_back_reason(cause);
        // A wait that ended with the task, or one from before the task kept its waits, is logged
        // again: the app reads the wait from the task, which follows the log.
        let logged = task.slot_stages.contains(&stage.id)
            && self.slot_wait(&task.id, &stage.id).is_some_and(|wait| {
                payload_text(&wait, "agent") == picked
                    && is_of_stage(&wait) == of_stage
                    && payload_text(&wait, "reason") == reason.as_deref()
            });
        if !logged {
            let message = format!(
                "The {} stage waits for a free agent slot ({working} at work, \
                 agents.maxRunningAgents is {limit}). It starts by itself",
                stage.id
            );
            let mut warning = json!({ "kind": AGENT_SLOT, "stage": stage.id, "message": message });
            if let Some(agent) = picked {
                warning["agent"] = json!(agent);
            }
            if of_stage {
                warning["picked"] = json!(true);
            }
            if let Some(reason) = reason {
                warning["reason"] = json!(reason);
            }
            self.record(&task.id, WORKSPACE_WARNING_EVENT, warning)?;
        }
        Ok(None)
    }

    /// The stages of all tasks that an agent works on now. One whose agent only needs the Resume of
    /// the owner keeps its slot: else a waiting stage takes it, and that Resume brings one agent
    /// too many.
    fn lanes_at_work(&self) -> HashSet<String> {
        let mut lanes = HashSet::new();
        for task in self.all_tasks() {
            if task.state.is_finished() {
                continue;
            }
            let Ok(step) = self.step_of(&task) else {
                continue;
            };
            for stage in step.stages() {
                let works = match lane_state(&task, &step, &stage.id) {
                    TaskState::Running => true,
                    TaskState::NeedsInput => self.needs_resume(&task, &stage.id),
                    _ => false,
                };
                if works && self.has_agent(&task, stage) {
                    lanes.insert(key(&task.id, &stage.id));
                }
            }
        }
        lanes
    }

    /// The agent of the stage waits for the Resume: a restart cut its turn, or its prompt could not
    /// be typed.
    fn needs_resume(&self, task: &Task, stage_id: &str) -> bool {
        (self.cut_prompt(&task.id, stage_id).is_some() || self.is_owed(&task.id, stage_id))
            && self
                .terminal_of(task, stage_id)
                .is_ok_and(|terminal| self.agent_runs(&task.id, &terminal))
    }

    /// Whether one more agent may work for the project of the task. For a resume that no person
    /// asks for now: it takes no slot itself.
    pub(super) fn has_free_slot(&self, task: &Task) -> bool {
        let Some(limit) = self.settings(task).agents.running_agents_limit() else {
            return true;
        };
        let mut lanes = self.lanes_at_work();
        lanes.extend(self.slots.lock().starting.iter().cloned());
        lanes.len() < limit
    }

    /// Whether an agent works on the stage: also on a context stage with a skill or an MCP server.
    pub(super) fn has_agent(&self, task: &Task, stage: &Stage) -> bool {
        run_by_agent(stage) || (stage.kind == StageKind::Context && self.is_agent_context(task))
    }

    /// The warning that the stage waits for a slot, when that is the newest word of the log about
    /// its start. The log keeps it for the next start of the daemon.
    pub(super) fn slot_wait(&self, task_id: &str, stage_id: &str) -> Option<TaskEvent> {
        let events = self.events(task_id);
        let waits = |event: &TaskEvent| payload_text(event, "kind") == Some(AGENT_SLOT);
        let mut newest_first = events.iter().rev().map(|stored| &stored.event);
        let newest = newest_first.find(|event| {
            payload_text(event, "stage") == Some(stage_id)
                && (event.kind == "stage.started" || waits(event))
        });
        newest.filter(|event| waits(event)).cloned()
    }

    /// Starts a stage. A start without a cause can be the next try of one that waited for a slot:
    /// it keeps the agent and the reason of that one.
    pub(super) fn start_as_waited(
        &self,
        task_id: &str,
        stage: &Stage,
        cause: Option<&TaskEvent>,
    ) -> StageResult<()> {
        let waited = match cause {
            None => self.slot_wait(task_id, &stage.id),
            Some(_) => None,
        };
        let Some(mut waited) = waited else {
            return self.start_stage_once(task_id, stage, cause);
        };
        let name = if is_of_stage(&waited) {
            key(task_id, &stage.id)
        } else {
            task_id.to_string()
        };
        // A newer pick takes the place of the one that waits.
        let newer = self.chosen_for(task_id, &stage.id);
        let picked = newer.or_else(|| payload_text(&waited, "agent").map(String::from));
        let picked = picked.filter(|_| !self.state().chosen_agents.contains_key(&name));
        if let Some(agent) = &picked {
            let mut state = self.state();
            state.chosen_agents.insert(name.clone(), agent.clone());
        }
        // The prompt reads the reason from a send back.
        waited.kind = "stage.reopened".into();
        let result = self.start_stage_once(task_id, stage, Some(&waited));
        if picked.is_some() {
            self.state().chosen_agents.remove(&name);
        }
        result
    }

    /// The start of a stage is over. One that found no slot waits from now on, not before: the
    /// stage takes no second start while the first one runs.
    pub(super) fn queue_for_slot(&self, task_id: &str) {
        {
            let mut slots = self.slots.lock();
            if !slots.parked.remove(task_id) {
                return;
            }
            slots.waiting.insert(task_id.to_string());
        }
        // A slot may have come free since the count.
        self.start_waiting_for_slot();
    }

    /// Keeps the list of the waiting tasks in step with an event of one.
    pub(super) fn follow_slot_task(&self, task: &Task, event: &TaskEvent, moved: bool) {
        if moved {
            // The move starts the stage itself, with its cause: a second start could come first and
            // lose the reason of a send back. With no free slot it waits again.
            self.slots.lock().waiting.remove(&task.id);
        } else if event.source != "system" && self.slot_stage_ready(task) {
            // An unblock starts nothing by itself, and a restart while blocked forgot the wait. Not
            // for the daemon's own events: a start that fails must not try again without end.
            self.slots.lock().waiting.insert(task.id.clone());
        }
    }

    /// Whether a stage that waits for a slot can start: not while the task is blocked.
    fn slot_stage_ready(&self, task: &Task) -> bool {
        !task.slot_stages.is_empty()
            && self.step_of(task).is_ok_and(|step| {
                step.stages().iter().any(|stage| {
                    task.slot_stages.contains(&stage.id)
                        && lane_state(task, &step, &stage.id) == TaskState::Ready
                })
            })
    }

    /// Starts the stages that wait for a slot, as many as there are free ones.
    pub(super) fn start_waiting_for_slot(&self) {
        let ids: Vec<String> = self.slots.lock().waiting.iter().cloned().collect();
        if ids.is_empty() {
            return;
        }
        let limit_of = |id: String| {
            let task = self.task(&id).ok().filter(|task| !task.state.is_finished());
            let ready = task
                .as_ref()
                .is_some_and(|task| !self.is_removing(&task.id) && self.slot_stage_ready(task));
            let limit = task.map(|task| self.settings(&task).agents.running_agents_limit());
            (id, limit, ready)
        };
        let waiting: Vec<_> = ids.into_iter().map(limit_of).collect();
        let mut lanes = self.lanes_at_work();
        let mut free = Vec::new();
        {
            let mut slots = self.slots.lock();
            lanes.extend(slots.starting.iter().cloned());
            for (id, limit, ready) in waiting {
                let Some(limit) = limit else {
                    slots.waiting.remove(&id);
                    continue;
                };
                // One that cannot start keeps its wait and leaves the slot to the next task.
                if !ready || limit.is_some_and(|limit| lanes.len() + free.len() >= limit) {
                    continue;
                }
                if slots.waiting.remove(&id) {
                    free.push(id);
                }
            }
        }
        for id in free {
            self.start_in_background(&id, &[TaskState::Ready], None);
        }
    }

    /// Whether the last start by hand found no slot: the stage starts by itself.
    pub fn waits_for_slot(&self, task_id: &str) -> bool {
        self.slots.lock().refused.contains(task_id)
    }

    pub(super) fn forget_slot_wait(&self, task_id: &str) {
        self.slots.lock().refused.remove(task_id);
    }
}
