//! `agents.maxRunningAgents`: a new stage waits while that many agents work. Counted are the
//! stages at work of all tasks, not the idle agents: a parent that ended its turn to wait for its
//! subtasks must not hold the slot that they need.

use std::collections::{BTreeMap, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

use natamux_proto::events::task_event::TaskEvent;
use natamux_proto::stages::schema::Stage;
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_stages::actions::{lane_state, run_by_agent};
use serde_json::json;

use crate::stages::errors::StageResult;
use crate::stages::run::{StageRun, key};
use crate::stages::runner::payload_text;
use crate::workspaces::setup_script::WORKSPACE_WARNING_EVENT;

/// The `kind` of the warning that a stage waits for a slot.
const AGENT_SLOT: &str = "agent-slot";

/// A start that found no slot, for its next try.
struct Held {
    cause: Option<TaskEvent>,
    /// The agent a person picked for this start.
    agent: Option<String>,
}

#[derive(Default)]
struct SlotState {
    /// The stages that take a slot and are not `running` yet.
    starting: HashSet<String>,
    /// Goes up when `starting` loses one, so a count of the lanes read before is not used.
    ended: u64,
    /// Tasks whose start found no slot and still runs.
    parked: BTreeMap<String, Held>,
    /// Tasks that wait for a slot. The lowest id starts first.
    waiting: BTreeMap<String, Held>,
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
    /// so. A stage that goes on (`resumed`) never waits.
    pub(super) fn take_slot(
        &self,
        task: &Task,
        stage: &Stage,
        cause: Option<&TaskEvent>,
        resumed: bool,
    ) -> StageResult<Option<Slot<'_>>> {
        let limit = self.settings(task).agents.running_agents_limit();
        let limit = limit.filter(|_| !resumed && run_by_agent(stage));
        let lane = key(&task.id, &stage.id);
        let agent = self.state().chosen_agents.get(&task.id).cloned();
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
                    let cause = cause.cloned();
                    slots.parked.insert(task.id.clone(), Held { cause, agent });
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
        if !self.logged_slot_wait(&task.id, &stage.id) {
            let message = format!(
                "The {} stage waits for a free agent slot ({working} at work, \
                 agents.maxRunningAgents is {limit}). It starts by itself",
                stage.id
            );
            let warning = json!({ "kind": AGENT_SLOT, "stage": stage.id, "message": message });
            self.record(&task.id, WORKSPACE_WARNING_EVENT, warning)?;
        }
        Ok(None)
    }

    /// The stages of all tasks that an agent works on now.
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
                let running = lane_state(&task, &step, &stage.id) == TaskState::Running;
                if running && run_by_agent(stage) {
                    lanes.insert(key(&task.id, &stage.id));
                }
            }
        }
        lanes
    }

    /// Whether the newest word of the log about the stage is that it waits for a slot. The log
    /// keeps it for the next start of the daemon.
    pub(super) fn logged_slot_wait(&self, task_id: &str, stage_id: &str) -> bool {
        let events = self.events(task_id);
        let waits = |event: &TaskEvent| payload_text(event, "kind") == Some(AGENT_SLOT);
        let mut newest_first = events.iter().rev().map(|stored| &stored.event);
        let newest = newest_first.find(|event| {
            payload_text(event, "stage") == Some(stage_id)
                && (event.kind == "stage.started" || waits(event))
        });
        newest.is_some_and(waits)
    }

    /// The start of a stage is over. One that found no slot waits from now on, not before: the
    /// stage takes no second start while the first one runs.
    pub(super) fn queue_for_slot(&self, task_id: &str) {
        {
            let mut slots = self.slots.lock();
            let Some(held) = slots.parked.remove(task_id) else {
                return;
            };
            slots.waiting.insert(task_id.to_string(), held);
        }
        // A slot may have come free since the count.
        self.start_waiting_for_slot();
    }

    /// Starts the stages that wait for a slot, as many as there are free ones.
    pub(super) fn start_waiting_for_slot(&self) {
        let ids: Vec<String> = self.slots.lock().waiting.keys().cloned().collect();
        if ids.is_empty() {
            return;
        }
        let limit_of = |id: String| {
            let task = self.task(&id).ok().filter(|task| !task.state.is_finished());
            let limit = task.map(|task| self.settings(&task).agents.running_agents_limit());
            (id, limit)
        };
        let waiting: Vec<_> = ids.into_iter().map(limit_of).collect();
        let mut lanes = self.lanes_at_work();
        let mut free = Vec::new();
        {
            let mut slots = self.slots.lock();
            lanes.extend(slots.starting.iter().cloned());
            for (id, limit) in waiting {
                let Some(limit) = limit else {
                    slots.waiting.remove(&id);
                    continue;
                };
                if limit.is_some_and(|limit| lanes.len() + free.len() >= limit) {
                    continue;
                }
                if let Some(held) = slots.waiting.remove(&id) {
                    free.push((id, held));
                }
            }
        }
        for (id, held) in free {
            self.start_with_slot(&id, held);
        }
    }

    fn start_with_slot(&self, task_id: &str, held: Held) {
        let id = task_id.to_string();
        self.background_start(task_id, move |run, _| {
            let picked = held.agent.is_some();
            if let Some(agent) = held.agent {
                run.state().chosen_agents.insert(id.clone(), agent);
            }
            if let Err(error) = run.start_lanes(&id, &[TaskState::Ready], held.cause.as_ref()) {
                eprintln!("Could not start the stages of {id}: {error}");
            }
            if picked {
                run.state().chosen_agents.remove(&id);
            }
        });
    }

    /// Whether the last start by hand found no slot: the stage starts by itself.
    pub fn waits_for_slot(&self, task_id: &str) -> bool {
        self.slots.lock().refused.contains(task_id)
    }

    pub(super) fn forget_slot_wait(&self, task_id: &str) {
        self.slots.lock().refused.remove(task_id);
    }
}
