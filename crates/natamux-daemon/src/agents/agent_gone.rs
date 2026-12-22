//! Finds the lanes that look at work with no agent behind them, once a minute: an agent that ended
//! with no error (`/exit`, exit code 0, a killed shell), one that never came up, and one whose
//! hooks told of no turn since it got its prompt, such as one that waits at an update screen. Each
//! is told once per launch, as a question to the owner (`lane_report`). Nothing is ended here and
//! nothing starts again. An agent that ended with an error is told at once by `GenericSignals`.
//!
//! Only the launches of this daemon are watched, so a restart or an update asks about no old lane.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use natamux_agents::launch::runs_program;
use natamux_core::privacy::redact::redact_text;
use natamux_proto::tasks::task::TaskState;
use serde_json::json;

use crate::agents::agent_exit::stage_left;
use crate::agents::generic_signals::has_hooks;
use crate::agents::idle_pause::AgentRunsIn;
use crate::agents::lane_report::{GONE, UNCONFIRMED, report_lane, state_of_lane};
use crate::agents::runner::AgentLaunch;
use crate::shared::scheduler::{Scheduler, TimerId};
use crate::tasks::service::TaskService;

pub type CommandsIn = dyn Fn(&str, &str) -> Option<Vec<String>> + Send + Sync;
pub type ScreenOf = dyn Fn(&str, &str) -> Option<String> + Send + Sync;

pub struct AgentGoneOptions {
    pub scheduler: Arc<Scheduler>,
    /// The time between two checks, and the time a new agent has to come up, in ms.
    pub minute_ms: u64,
    pub tasks: TaskService,
    /// From the shared process list: a timer must not start a `ps` of its own per shell.
    pub agent_runs: Arc<AgentRunsIn>,
    /// The command lines under a shell, from the same list.
    pub commands: Arc<CommandsIn>,
    /// Whether the shell is paused, or waits to come back: its agent is gone on purpose.
    pub asleep: Arc<AgentRunsIn>,
    /// The last lines the shell shows.
    pub screen_of: Arc<ScreenOf>,
}

#[derive(Clone)]
struct Watched {
    launch: AgentLaunch,
    at: u64,
    /// A hook of the agent came: it works, or worked.
    heard: bool,
    /// A check found it running.
    ran: bool,
    /// The last check did not find it. Told at the next one: a stage may start it again meanwhile.
    missing: bool,
    /// What its shell showed at the last check. The same text twice: the agent does nothing.
    screen: Option<String>,
    /// It was told as unconfirmed.
    told: bool,
}

#[derive(Default)]
struct State {
    /// The last launch of each shell, by "<task>/<terminal>".
    launches: HashMap<String, Watched>,
    timer: Option<TimerId>,
    stopped: bool,
}

pub struct AgentGone {
    options: AgentGoneOptions,
    state: Mutex<State>,
    this: Weak<AgentGone>,
}

fn key_of(task_id: &str, terminal: &str) -> String {
    format!("{task_id}/{terminal}")
}

impl AgentGone {
    pub fn new(options: AgentGoneOptions) -> Arc<AgentGone> {
        Arc::new_cyclic(|this| AgentGone {
            options,
            state: Mutex::new(State::default()),
            this: this.clone(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Checks once a minute from now on.
    pub fn start(&self) {
        self.lock().stopped = false;
        self.arm();
    }

    /// Before the shutdown ends the shells: their agents are not gone.
    pub fn stop(&self) {
        let mut state = self.lock();
        state.stopped = true;
        self.options.scheduler.clear(&mut state.timer);
    }

    pub fn note_launch(&self, launch: &AgentLaunch) {
        let watched = Watched {
            launch: launch.clone(),
            at: self.options.scheduler.now(),
            heard: false,
            ran: false,
            missing: false,
            screen: None,
            told: false,
        };
        let key = key_of(&launch.task_id, &launch.terminal);
        self.lock().launches.insert(key, watched);
    }

    /// A hook came from a shell. This runs for each hook.
    pub fn note_hook(&self, task_id: &str, terminal: &str) {
        if let Some(watched) = self.lock().launches.get_mut(&key_of(task_id, terminal)) {
            watched.heard = true;
        }
    }

    fn arm(&self) {
        let mut state = self.lock();
        if state.stopped {
            return;
        }
        let this = self.this.clone();
        let timer = self
            .options
            .scheduler
            .after(self.options.minute_ms, move || {
                if let Some(this) = this.upgrade() {
                    this.tick();
                }
            });
        state.timer = Some(timer);
    }

    fn tick(&self) {
        if !self.lock().launches.is_empty() {
            let this = self.this.clone();
            // A check reads processes and event logs, so it must not hold the timers.
            self.options.scheduler.off_thread(move || {
                if let Some(this) = this.upgrade() {
                    this.check();
                }
            });
        }
        self.arm();
    }

    /// Looks at each launch that had time to come up.
    pub fn check(&self) {
        let now = self.options.scheduler.now();
        let due: Vec<Watched> = self
            .lock()
            .launches
            .values()
            .filter(|watched| now.saturating_sub(watched.at) >= self.options.minute_ms)
            .cloned()
            .collect();
        for before in due {
            let key = key_of(&before.launch.task_id, &before.launch.terminal);
            let after = self.look(before.clone());
            let mut state = self.lock();
            // Another agent may have started in the shell meanwhile.
            let Some(watched) = state
                .launches
                .get_mut(&key)
                .filter(|watched| watched.at == before.at)
            else {
                continue;
            };
            match after {
                Some(after) => {
                    let heard = watched.heard;
                    *watched = Watched { heard, ..after };
                }
                None => {
                    state.launches.remove(&key);
                }
            }
        }
    }

    /// Tells what is wrong with a launch, and gives what to know of it at the next check. None:
    /// it needs no more checks.
    fn look(&self, mut watched: Watched) -> Option<Watched> {
        let options = &self.options;
        let (task_id, terminal) = (&watched.launch.task_id, &watched.launch.terminal);
        let task = options.tasks.get_task(task_id).ok()?;
        if task.state.is_finished() || task.workspace.is_none() {
            return None;
        }
        if task.without_agent == Some(true) || (options.asleep)(task_id, terminal) {
            watched.missing = false;
            return Some(watched);
        }
        if (options.agent_runs)(task_id, terminal) || self.program_runs(&watched.launch) {
            watched.ran = true;
            watched.missing = false;
            if self.is_silent(&watched) {
                self.check_silent(&mut watched);
            }
            return Some(watched);
        }
        // A shell that no stage at work uses may stand empty.
        let Some(stage) = stage_left(&options.tasks, task_id, terminal) else {
            watched.missing = false;
            return Some(watched);
        };
        if !watched.missing {
            watched.missing = true;
            return Some(watched);
        }
        // The shutdown ended the shells while this check ran.
        if self.lock().stopped {
            return Some(watched);
        }
        self.tell_gone(&watched, &stage);
        None
    }

    /// Whether the program of the agent runs under the shell. An agent that is a shell script shows
    /// only a shell in the foreground while it works.
    fn program_runs(&self, launch: &AgentLaunch) -> bool {
        let commands = (self.options.commands)(&launch.task_id, &launch.terminal);
        let mut lines = commands.iter().flatten();
        lines.any(|line| runs_program(line, &launch.program))
    }

    /// Only an agent with hooks can be silent: the others never tell of a turn.
    fn is_silent(&self, watched: &Watched) -> bool {
        let prompted = watched.launch.prompted && has_hooks(&watched.launch.agent);
        prompted && !watched.heard && !watched.told
    }

    fn check_silent(&self, watched: &mut Watched) {
        let tasks = &self.options.tasks;
        let (task_id, terminal) = (&watched.launch.task_id, &watched.launch.terminal);
        let screen = (self.options.screen_of)(task_id, terminal);
        if screen.is_none() || screen != watched.screen {
            watched.screen = screen;
            return;
        }
        let Some(stage) = stage_left(tasks, task_id, terminal) else {
            return;
        };
        // A lane that asks already, such as for a sign-in, has its reason.
        if state_of_lane(tasks, task_id, &stage) != Some(TaskState::Running) {
            return;
        }
        let message = format!(
            "The start of the agent in Terminal {terminal} is not confirmed: it told of no turn \
             since it got its prompt. It may wait at a screen of its own. Look at Terminal \
             {terminal}"
        );
        let shown = screen.map(|screen| redact_text(screen.trim()));
        let facts = json!({ "lastOutput": shown });
        let lane = (stage.as_str(), terminal.as_str());
        report_lane(tasks, task_id, lane, UNCONFIRMED, facts, &message);
        watched.told = true;
    }

    fn tell_gone(&self, watched: &Watched, stage: &str) {
        let tasks = &self.options.tasks;
        let (task_id, terminal) = (&watched.launch.task_id, &watched.launch.terminal);
        let (reason, what) = if watched.heard || watched.ran {
            ("exited", "ended before the stage was done")
        } else {
            ("never-started", "never came up")
        };
        let message =
            format!("The agent in Terminal {terminal} {what}. Resume the stage to start it again");
        let facts = json!({ "reason": reason });
        let lane = (stage, terminal.as_str());
        report_lane(tasks, task_id, lane, GONE, facts, &message);
    }
}
