//! The agent a person picks for a stage that stopped. It takes the place of the one that worked
//! there, also of the stage's own agent, until the stage starts anew. The pick travels in the
//! `agent.resumed` event: the start runs later, on a thread of its own, and also after a restart.

use std::sync::Arc;

use natamux_agents::custom::agent_kind;
use natamux_agents::launch::is_launchable;
use natamux_core::stages::terminal_lane::{StageAgent, stage_agent};
use natamux_proto::events::task_event::TaskEvent;
use natamux_proto::stages::schema::Stage;
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_stages::actions::{lane_state, run_by_agent};
use serde_json::{Value, json};

use crate::stages::errors::{StageResult, action};
use crate::stages::run::{EventInput, StageRun, Work, key};
use crate::stages::runner::payload_text;

/// The agent of a task that names none.
pub(crate) const DEFAULT_AGENT: &str = "claude-code";

/// Goes after the stage prompt of an agent that takes the place of another one.
pub const OTHER_AGENT_NOTE: &str = "Another agent worked on this stage before you. Its work is \
in this folder: read git status, the diff and the stage files before you go on.";

/// What a start by a person names. With no agent, each stage goes on with the one it has. With no
/// stage, the agent is for every stage of the current step that stopped.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pick<'a> {
    pub agent: Option<&'a str>,
    pub stage: Option<&'a str>,
}

impl<'a> From<&'a str> for Pick<'a> {
    fn from(agent: &'a str) -> Pick<'a> {
        Pick {
            agent: Some(agent),
            stage: None,
        }
    }
}

impl<'a> Pick<'a> {
    fn is_for(&self, stage_id: &str) -> bool {
        self.stage.is_none_or(|stage| stage == stage_id)
    }

    pub(super) fn agent_for(&self, stage_id: &str) -> Option<&'a str> {
        self.agent.filter(|_| self.is_for(stage_id))
    }

    /// The name of the pick in `chosen_agents`. One for a stage must not go to those beside it.
    pub(super) fn name_in(&self, task_id: &str) -> String {
        let of_stage = self.stage.filter(|_| self.agent.is_some());
        of_stage.map_or_else(|| task_id.to_string(), |stage| key(task_id, stage))
    }
}

/// A `Pick` kept for later.
pub(super) struct HeldPick {
    agent: Option<String>,
    stage: Option<String>,
}

impl HeldPick {
    pub(super) fn new(pick: Pick<'_>) -> HeldPick {
        HeldPick {
            agent: pick.agent.map(String::from),
            stage: pick.stage.map(String::from),
        }
    }

    pub(super) fn get(&self) -> Pick<'_> {
        Pick {
            agent: self.agent.as_deref(),
            stage: self.stage.as_deref(),
        }
    }
}

/// What a stage gives `agent` on its start. The stage's words are for its own agent, or for the
/// task's when it has none: any other agent may not know them. An agent picked for one stage of a
/// group does not become the task's: the other stages of the group go on with that one.
pub(super) fn own_for(task: &Task, stage: &Stage, in_group: bool, agent: &str) -> StageAgent {
    let own = stage_agent(stage);
    let usual = own.agent.as_deref().or(task.agent.as_deref());
    if usual.unwrap_or(DEFAULT_AGENT) == agent {
        return own;
    }
    let named = in_group || own.agent.is_some() || own.args.is_some();
    StageAgent {
        agent: named.then(|| agent.to_string()),
        args: None,
    }
}

/// A stage in this state waits for a person: its agent works on nothing, and another one can take
/// its place.
pub(super) fn is_stopped(state: TaskState) -> bool {
    matches!(
        state,
        TaskState::Failed | TaskState::Idle | TaskState::NeedsInput
    )
}

/// The agent of a launch in the terminal. One that came back in its shell after a restart is not
/// a new start.
fn launched_in<'a>(event: &'a TaskEvent, terminal: &str) -> Option<&'a str> {
    let restored = event.payload.get("restored") == Some(&Value::Bool(true));
    let here = event.kind == "agent.launched" && payload_text(event, "terminal") == Some(terminal);
    payload_text(event, "agent").filter(|_| here && !restored)
}

impl StageRun {
    /// The agent of a start that a person did not pick one for: the task's.
    pub(super) fn agent_to_start(&self, task_id: &str, pick: Pick<'_>) -> StageResult<String> {
        if let Some(agent) = pick.agent {
            return Ok(agent.into());
        }
        let own = self.task(task_id)?.agent;
        let own = own.filter(|agent| is_launchable(agent));
        Ok(own.unwrap_or_else(|| DEFAULT_AGENT.into()))
    }

    /// Keeps the agent of a start by a person in `chosen_agents`, and returns its name there.
    pub(super) fn choose(&self, task_id: &str, pick: Pick<'_>) -> StageResult<String> {
        let agent = self.agent_to_start(task_id, pick)?;
        let name = pick.name_in(task_id);
        let usual = self.task(task_id)?.agent;
        // With no agent named, a stage that waits for a slot keeps the one picked for it.
        if pick.agent.is_some() || usual.as_deref().unwrap_or(DEFAULT_AGENT) != agent {
            self.state().chosen_agents.insert(name.clone(), agent);
        }
        Ok(name)
    }

    /// The agent a person picked for a stage that starts now.
    pub(super) fn chosen_for(&self, task_id: &str, stage_id: &str) -> Option<String> {
        let state = self.state();
        let of_stage = state.chosen_agents.get(&key(task_id, stage_id));
        of_stage
            .or_else(|| state.chosen_agents.get(task_id))
            .cloned()
    }

    /// The agent of a stage that starts anew, what the stage gives it, and whether a person
    /// picked it for this very stage. Only such a pick goes before the stage's own agent.
    pub(super) fn agent_at_start(
        &self,
        task: &Task,
        stage: &Stage,
        chosen: Option<String>,
    ) -> StageResult<(String, StageAgent, bool)> {
        let name = key(&task.id, &stage.id);
        let picked = self.state().chosen_agents.get(&name).cloned();
        if let Some(agent) = picked {
            let own = own_for(task, stage, self.step_of(task)?.is_group(), &agent);
            return Ok((agent, own, true));
        }
        let own = stage_agent(stage);
        let agent = own.agent.clone().or(chosen);
        let agent = agent.or_else(|| task.agent.clone());
        Ok((agent.unwrap_or_else(|| DEFAULT_AGENT.into()), own, false))
    }

    /// Whether the last agent that Natamux started in a terminal was for one stage only: the
    /// stage's own, or one a person picked for it in a group.
    pub(super) fn launched_for_stage(&self, task_id: &str, terminal: &str) -> bool {
        let events = self.events(task_id);
        let mut newest_first = events.iter().rev().map(|stored| &stored.event);
        let newest = newest_first.find(|event| launched_in(event, terminal).is_some());
        newest.is_some_and(|event| payload_text(event, "stage").is_some())
    }

    /// The agent that Natamux started last in a terminal of a task.
    pub(super) fn last_launched(&self, task_id: &str, terminal: &str) -> Option<String> {
        let events = self.events(task_id);
        let mut newest_first = events.iter().rev();
        newest_first
            .find_map(|stored| launched_in(&stored.event, terminal))
            .map(String::from)
    }

    /// Whether an agent other than `agent` worked in a terminal: the last one Natamux started
    /// there, unless a person runs `agent` there now, else one that a person runs there.
    fn other_agent_in(&self, task_id: &str, terminal: &str, agent: &str) -> bool {
        let Some(launched) = self.last_launched(task_id, terminal) else {
            let runs = self.agent_in(task_id, terminal);
            return runs.is_some_and(|runs| runs != agent);
        };
        if launched == agent {
            return false;
        }
        // The processes of a custom agent show the agent it is based on.
        agent_kind(&launched) == agent || self.agent_in(task_id, terminal).as_deref() != Some(agent)
    }

    /// Whether a pick by a person changes the agent of a terminal: as `other_agent_in`, and also
    /// when a person quit the picked agent and runs another one there now. The start of a stage
    /// asks `other_agent_in`: it leaves an agent that was started by hand.
    pub(super) fn gives_way(&self, task_id: &str, terminal: &str, agent: &str) -> bool {
        let other = |runs: String| agent_kind(&runs) != agent_kind(agent);
        self.other_agent_in(task_id, terminal, agent)
            || self.agent_in(task_id, terminal).is_some_and(other)
    }

    /// The agent a person picked for this round of a stage. None once another one was started in
    /// its terminal.
    pub(super) fn picked_agent(
        &self,
        task_id: &str,
        stage_id: &str,
        terminal: &str,
    ) -> Option<String> {
        let events = self.events(task_id);
        let mut launched = None;
        for stored in events.iter().rev().filter(|stored| stored.accepted) {
            let event = &stored.event;
            let launch = launched_in(event, terminal);
            launched = launched.or(launch);
            if payload_text(event, "stage") != Some(stage_id) {
                continue;
            }
            let started = event.kind == "stage.started";
            let pick = if started {
                payload_text(event, "picked")
            } else if event.kind == "agent.resumed" && event.source != "agent" {
                payload_text(event, "agent")
            } else {
                // A pick for a stage at work whose agent is gone is only in its launch.
                launch
            };
            if let Some(agent) = pick {
                let stands = launched.is_none_or(|launched| launched == agent);
                return stands.then(|| agent.to_string());
            }
            if started {
                return None;
            }
        }
        None
    }

    /// The stages of the current step whose agent failed go on where they stopped, as Resume
    /// does, or with the agent that was picked for them. One that is idle or waits for input goes
    /// on only when another agent takes over, or a script that looks like one is in its terminal:
    /// for its own one there is Resume. False when no stage goes on.
    pub(super) fn go_on_by_hand(&self, task_id: &str, pick: Pick<'_>) -> StageResult<bool> {
        Ok(!self.resume_stopped(task_id, pick, true)?.is_empty())
    }

    /// Resumes the stopped stages of the current step that another agent takes over, and with
    /// `own_too` also the failed ones that go on with their own. Returns their terminals. An error
    /// when a stage went on before its picked agent could take over.
    pub(super) fn resume_stopped(
        &self,
        task_id: &str,
        pick: Pick<'_>,
        own_too: bool,
    ) -> StageResult<Vec<String>> {
        let task = self.task(task_id)?;
        let step = self.step_of(&task)?;
        let mut resumed = Vec::new();
        let mut terminals = Vec::new();
        for stage in step.stages() {
            if !run_by_agent(stage) {
                continue;
            }
            let picked = pick.agent_for(&stage.id);
            let terminal = self.terminal_of(&task, &stage.id)?;
            let goes_on = match (lane_state(&task, &step, &stage.id), picked) {
                (TaskState::Failed, _) if own_too => true,
                (state, picked) if is_stopped(state) => {
                    picked.is_some_and(|agent| self.gives_way(task_id, &terminal, agent))
                        || (pick.is_for(&stage.id) && self.script_agent_in(task_id, &terminal))
                }
                _ => false,
            };
            if !goes_on {
                continue;
            }
            self.refuse_held_resume(task_id, Some(&stage.id), picked)?;
            let mut payload = json!({ "stage": stage.id });
            if let Some(agent) = picked {
                payload["agent"] = json!(agent);
            }
            resumed.push((stage.id.as_str(), terminal, payload));
        }
        let mut starts = Vec::new();
        let mut lost = None;
        for (stage, terminal, payload) in resumed {
            let before = self.state().start_work.get(task_id).cloned();
            let input = EventInput::new("human", "agent.resumed", payload);
            // The stage can go on by itself since its state was read, as at the reset of a plan.
            if !self.apply(task_id, &input)?.accepted {
                // A second click finds the agent of the first one.
                let agent = pick.agent_for(stage).filter(|agent| {
                    self.picked_agent(task_id, stage, &terminal).as_deref() != Some(*agent)
                        && self.gives_way(task_id, &terminal, agent)
                });
                lost = lost.or(agent.map(|agent| (stage, agent)));
                continue;
            }
            terminals.push(terminal);
            let now = self.state().start_work.get(task_id).cloned();
            let new = |now: &Arc<Work>| before.as_ref().is_none_or(|old| !Arc::ptr_eq(now, old));
            starts.extend(now.filter(new));
        }
        // Each start is listed in place of the one before it. A second start by hand waits for the
        // listed one only, and would launch the agent of an earlier stage again.
        if starts.len() > 1 {
            self.background_start(task_id, move |_, _| {
                for start in starts {
                    start.wait();
                }
            });
        }
        if let Some((stage, agent)) = lost {
            return Err(action(format!(
                "{task_id}: the {stage} stage went on already, so {agent} was not started"
            )));
        }
        Ok(terminals)
    }

    /// Before the agent that a person picked starts in a terminal, the one it takes the place of
    /// ends. True when one ended.
    pub(super) fn end_for_pick(&self, task_id: &str, terminal: &str, agent: &str) -> bool {
        let ends = self.gives_way(task_id, terminal, agent) && self.agent_to_end(task_id, terminal);
        if ends {
            self.close_shell_now(task_id, terminal);
        }
        ends
    }

    /// Before a launch line goes to a terminal: an agent that is a shell script ends there, or the
    /// line would be its input. True when one ended.
    pub(super) fn end_script_agent(&self, task_id: &str, terminal: &str) -> bool {
        let ends = self.script_agent_in(task_id, terminal);
        if ends {
            self.close_shell_now(task_id, terminal);
        }
        ends
    }

    /// Before `agent` starts in a terminal: another one that still runs there ends, so no two
    /// agents write in one worktree.
    pub(super) fn end_other_agent(&self, task_id: &str, terminal: &str, agent: &str) {
        if self.other_agent_in(task_id, terminal, agent) && self.agent_to_end(task_id, terminal) {
            self.close_shell_now(task_id, terminal);
        }
    }
}
