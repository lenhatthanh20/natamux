//! The `agents` part of a project's settings.

use std::collections::BTreeMap;

use serde::Deserialize;

/// An idle agent that no one looks at pauses after this many minutes when the project sets none.
pub const DEFAULT_PAUSE_IDLE_MINUTES: u64 = 30;
/// The minutes `agents.pauseIdleAfterMinutes` may hold besides 0 (off).
pub const PAUSE_IDLE_MINUTES: std::ops::RangeInclusive<u64> = 5..=1440;
/// A subtask's question to its parent goes to the owner after this many minutes when the project
/// sets none.
pub const DEFAULT_ASK_PARENT_MINUTES: u64 = 15;
/// The minutes `agents.askParentMinutes` may hold.
pub const ASK_PARENT_MINUTES: std::ops::RangeInclusive<u64> = 1..=1440;
/// The minutes `agents.subtaskIdleMinutes` and `agents.subtaskQuietMinutes` may hold besides 0
/// (off).
pub const SUBTASK_STALL_MINUTES: std::ops::RangeInclusive<u64> = 1..=1440;
/// The open subtasks of one task when the project sets no limit.
pub const DEFAULT_OPEN_SUBTASKS: usize = 5;
/// The number `agents.maxOpenSubtasks` may hold.
pub const OPEN_SUBTASKS: std::ops::RangeInclusive<u64> = 1..=20;
/// The number `agents.maxRunningAgents` may hold besides 0 (off).
pub const RUNNING_AGENTS: std::ops::RangeInclusive<u64> = 1..=100;

/// `agentSettingsSchema`: `permission_mode` is `auto` or `ask`. `max_send_backs` is the most
/// times an agent may send a task back from one stage before it waits for a person; None: no
/// limit. `pause_idle_after_minutes`: read it with `pause_idle_minutes`. `ask_parent_minutes`:
/// read it with `ask_parent_minutes()`. `max_open_subtasks` and `max_running_agents`: read them with
/// `open_subtasks_limit` and `running_agents_limit`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSettings {
    #[serde(default = "auto")]
    pub permission_mode: String,
    #[serde(default)]
    pub max_send_backs: Option<usize>,
    #[serde(default)]
    pub pause_idle_after_minutes: Option<u64>,
    #[serde(default)]
    pub ask_parent_minutes: Option<u64>,
    /// The next stage of a parent also waits while the pull request of a done subtask is open.
    #[serde(default)]
    pub wait_for_merged_subtasks: bool,
    /// The notices of a subtask that may be stalled. They are off when left out: the minutes
    /// before one that ended its turn without `natamux done`, or that is quiet, and a review gate.
    #[serde(default)]
    pub subtask_idle_minutes: Option<u64>,
    #[serde(default)]
    pub subtask_quiet_minutes: Option<u64>,
    #[serde(default)]
    pub subtask_review_notice: bool,
    #[serde(default)]
    pub max_open_subtasks: Option<usize>,
    #[serde(default)]
    pub max_running_agents: Option<usize>,
    /// Names of the user's own programs that run a known agent, each with that agent's id.
    #[serde(default)]
    pub programs: BTreeMap<String, String>,
}

fn auto() -> String {
    "auto".into()
}

impl Default for AgentSettings {
    fn default() -> Self {
        AgentSettings {
            permission_mode: auto(),
            max_send_backs: None,
            pause_idle_after_minutes: None,
            ask_parent_minutes: None,
            wait_for_merged_subtasks: false,
            subtask_idle_minutes: None,
            subtask_quiet_minutes: None,
            subtask_review_notice: false,
            max_open_subtasks: None,
            max_running_agents: None,
            programs: BTreeMap::new(),
        }
    }
}

impl AgentSettings {
    /// The minutes after which an idle agent that no one looks at pauses; None: never.
    pub fn pause_idle_minutes(&self) -> Option<u64> {
        match self
            .pause_idle_after_minutes
            .unwrap_or(DEFAULT_PAUSE_IDLE_MINUTES)
        {
            0 => None,
            minutes => Some(minutes),
        }
    }

    /// The minutes after which a question to the parent goes to the owner.
    pub fn ask_parent_minutes(&self) -> u64 {
        self.ask_parent_minutes
            .unwrap_or(DEFAULT_ASK_PARENT_MINUTES)
    }

    /// The most open subtasks a task may have.
    pub fn open_subtasks_limit(&self) -> usize {
        self.max_open_subtasks.unwrap_or(DEFAULT_OPEN_SUBTASKS)
    }

    /// A stage waits while this many agents work, in all projects; None: no limit.
    pub fn running_agents_limit(&self) -> Option<usize> {
        self.max_running_agents.filter(|most| *most > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_idle_agent_pauses_after_30_minutes_unless_the_project_says_otherwise() {
        let read = |json: &str| {
            serde_json::from_str::<AgentSettings>(json)
                .unwrap()
                .pause_idle_minutes()
        };
        assert_eq!(read("{}"), Some(DEFAULT_PAUSE_IDLE_MINUTES));
        assert_eq!(DEFAULT_PAUSE_IDLE_MINUTES, 30);
        assert_eq!(read(r#"{"pauseIdleAfterMinutes":10}"#), Some(10));
        assert_eq!(read(r#"{"pauseIdleAfterMinutes":0}"#), None);
        assert_eq!(AgentSettings::default().pause_idle_minutes(), Some(30));
    }

    #[test]
    fn a_question_to_the_parent_goes_to_the_owner_after_15_minutes_by_default() {
        let read = |json: &str| {
            serde_json::from_str::<AgentSettings>(json)
                .unwrap()
                .ask_parent_minutes()
        };
        assert_eq!(read("{}"), 15);
        assert_eq!(DEFAULT_ASK_PARENT_MINUTES, 15);
        assert_eq!(read(r#"{"askParentMinutes":5}"#), 5);
        assert_eq!(AgentSettings::default().ask_parent_minutes(), 15);
    }

    #[test]
    fn a_task_may_have_5_open_subtasks_and_any_number_of_agents_by_default() {
        let read = |json: &str| {
            let settings = serde_json::from_str::<AgentSettings>(json).unwrap();
            (
                settings.open_subtasks_limit(),
                settings.running_agents_limit(),
            )
        };
        assert_eq!(read("{}"), (5, None));
        assert_eq!(read(r#"{"maxRunningAgents":0}"#), (5, None));
        let both = r#"{"maxOpenSubtasks":8,"maxRunningAgents":3}"#;
        assert_eq!(read(both), (8, Some(3)));
    }
}
