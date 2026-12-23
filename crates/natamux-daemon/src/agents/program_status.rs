//! What Claude Code says about itself on its terminal (the Program Status Protocol, OSC 7501).
//! Claude Code runs no hook when the user stops a turn with Esc, so its lane would look at work
//! until the next prompt. One fact is used to close that gap: Claude says that it is idle while its
//! hooks say that a turn goes on, and no hook follows. Hooks win over everything else here.
//!
//! Any program can print such a report, so only a terminal where Natamux started Claude Code is
//! read, the agent must still run there, and a report ends a turn but never reports a stage done.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use natamux_agents::custom::agent_kind;
use natamux_agents::hooks::{NormalizedHook, Signal};
use serde_json::{Map, json};

use super::errors::HookError;
use super::hook_service::HookService;
use super::hook_turns::STATUS_HOOK;
use super::runner::AgentLaunch;
use super::status_scan::{Said, StatusScan};
use crate::shared::scheduler::Scheduler;
use crate::stages::runner::StageRunner;

const CLAUDE_CODE: &str = "claude-code";

/// How long no hook may follow an idle report. A turn that ends by itself sends its `Stop` hook at
/// about the same time, over another way, and that hook knows more.
pub const IDLE_QUIET_MS: u64 = 3_000;

pub type InTerminal = dyn Fn(&str, &str) + Send + Sync;

/// What the statuses need of the rest of the daemon. Each gets a task and a terminal.
pub struct StatusLinks {
    pub scheduler: Arc<Scheduler>,
    /// Tells the program in the terminal that its reports are read.
    pub answer: Arc<InTerminal>,
    /// Whether an agent runs in the terminal now.
    pub runs: Arc<dyn Fn(&str, &str) -> bool + Send + Sync>,
    /// Claude waits at its prompt, and no hook told so.
    pub idle: Arc<InTerminal>,
}

/// A terminal where Natamux started Claude Code.
#[derive(Default)]
struct Shell {
    scan: StatusScan,
    /// One answer for each start: a shell that echoes would ask again with it.
    answered: bool,
    /// The hooks say that a turn goes on.
    turn_open: bool,
    /// The number of the idle report that no hook and no other state followed.
    idle: Option<u64>,
}

#[derive(Default)]
struct Shells {
    reports: u64,
    /// By task, then terminal: a lookup for each chunk of output makes no new key.
    by_task: HashMap<String, HashMap<String, Shell>>,
}

/// What a chunk of output asks for.
#[derive(Debug, Default, PartialEq, Eq)]
struct Heard {
    asks: bool,
    /// The number of a new idle report.
    idle: Option<u64>,
}

impl Shells {
    fn shell(&mut self, task_id: &str, terminal: &str) -> Option<&mut Shell> {
        self.by_task.get_mut(task_id)?.get_mut(terminal)
    }

    fn read(&mut self, task_id: &str, terminal: &str, data: &[u8]) -> Heard {
        let mut heard = Heard::default();
        let mut reports = self.reports;
        let Some(shell) = self.shell(task_id, terminal) else {
            return heard;
        };
        let Shell {
            scan,
            answered,
            turn_open,
            idle,
        } = shell;
        scan.read(data, |said| match said {
            Said::Asks => {
                heard.asks |= !*answered;
                *answered = true;
            }
            Said::Idle if *turn_open && idle.is_none() => {
                reports += 1;
                *idle = Some(reports);
                heard.idle = *idle;
            }
            Said::Idle => {}
            Said::Other => {
                *idle = None;
                heard.idle = None;
            }
        });
        self.reports = reports;
        heard
    }

    /// Whether the report is still the last word of the terminal.
    fn is_last(&mut self, task_id: &str, terminal: &str, report: u64) -> bool {
        self.shell(task_id, terminal)
            .is_some_and(|shell| shell.idle == Some(report))
    }

    /// As `is_last`, once: the report is used up.
    fn take(&mut self, task_id: &str, terminal: &str, report: u64) -> bool {
        let last = self.is_last(task_id, terminal, report);
        if last && let Some(shell) = self.shell(task_id, terminal) {
            shell.idle = None;
        }
        last
    }
}

#[derive(Default)]
pub struct ProgramStatuses {
    shells: Arc<Mutex<Shells>>,
    links: OnceLock<StatusLinks>,
}

fn lock(shells: &Mutex<Shells>) -> MutexGuard<'_, Shells> {
    shells.lock().unwrap_or_else(PoisonError::into_inner)
}

impl ProgramStatuses {
    /// Set once, at the daemon's start: the hooks and the terminals are made later.
    pub fn link(&self, links: StatusLinks) {
        let _ = self.links.set(links);
    }

    /// An agent started in a terminal: what the one before it said is over.
    pub fn note_launch(&self, launch: &AgentLaunch) {
        self.forget(&launch.task_id, &launch.terminal);
        if agent_kind(&launch.agent) == CLAUDE_CODE {
            let mut shells = lock(&self.shells);
            let of_task = shells.by_task.entry(launch.task_id.clone()).or_default();
            of_task.insert(launch.terminal.clone(), Shell::default());
        }
    }

    /// The shell of the terminal closed.
    pub fn forget(&self, task_id: &str, terminal: &str) {
        let mut shells = lock(&self.shells);
        if let Some(of_task) = shells.by_task.get_mut(task_id) {
            of_task.remove(terminal);
            if of_task.is_empty() {
                shells.by_task.remove(task_id);
            }
        }
    }

    /// Every hook wins over a report that came before it.
    pub fn note_hook(&self, task_id: &str, terminal: &str, signal: Signal) {
        let mut shells = lock(&self.shells);
        let Some(shell) = shells.shell(task_id, terminal) else {
            return;
        };
        shell.idle = None;
        match signal {
            Signal::Prompt => shell.turn_open = true,
            Signal::Activity | Signal::Asking => {}
            Signal::TurnEnded | Signal::TurnPaused | Signal::TurnAsked | Signal::Failed => {
                shell.turn_open = false;
            }
        }
    }

    /// Runs on the terminal's output path: one lock on a small map, and no other work for a
    /// terminal without Claude Code.
    pub fn on_output(&self, task_id: &str, terminal: &str, data: &[u8]) {
        let heard = lock(&self.shells).read(task_id, terminal, data);
        let Some(links) = self.links.get() else {
            return;
        };
        if heard.asks {
            // Here, not on another thread: Claude Code takes an answer to its next question (the
            // device attributes, which the app answers) for a no.
            (links.answer)(task_id, terminal);
        }
        if let Some(report) = heard.idle {
            self.wait_for_hooks(links, task_id, terminal, report);
        }
    }

    fn wait_for_hooks(&self, links: &StatusLinks, task_id: &str, terminal: &str, report: u64) {
        let shells = Arc::clone(&self.shells);
        let (runs, idle) = (Arc::clone(&links.runs), Arc::clone(&links.idle));
        let scheduler = Arc::clone(&links.scheduler);
        let (task_id, terminal) = (task_id.to_string(), terminal.to_string());
        links.scheduler.after(IDLE_QUIET_MS, move || {
            if !lock(&shells).is_last(&task_id, &terminal, report) {
                return;
            }
            // It reads the process list and writes events, so it must not hold the timers.
            scheduler.off_thread(move || {
                if !runs(&task_id, &terminal) {
                    return;
                }
                let last = lock(&shells).take(&task_id, &terminal, report);
                if last {
                    idle(&task_id, &terminal);
                }
            });
        });
    }
}

impl HookService {
    /// Claude Code waits at its prompt and no hook told so: its turn ended, as with the hook that
    /// Codex runs on Esc. Only a lane at work changes.
    pub fn status_idle(&self, task_id: &str, terminal: &str) -> Result<(), HookError> {
        if !self.lane_works(task_id, terminal)? {
            return Ok(());
        }
        let mut details = Map::new();
        details.insert("hook".into(), json!(STATUS_HOOK));
        let turn_end = NormalizedHook {
            signal: Signal::TurnEnded,
            cwd: None,
            details,
            summary: None,
            tool: None,
            transcript: None,
        };
        self.apply(CLAUDE_CODE, turn_end, Some(task_id), Some(terminal), false)?;
        Ok(())
    }
}

/// Links the statuses to the terminals and the hooks of the daemon.
pub(crate) fn link_daemon(
    statuses: &ProgramStatuses,
    stages: &StageRunner,
    hooks: &Arc<HookService>,
) {
    let terminals = stages.run.options.terminals.clone();
    let (stages, hooks) = (stages.clone(), Arc::downgrade(hooks));
    statuses.link(StatusLinks {
        scheduler: terminals.scheduler(),
        answer: Arc::new(move |task_id: &str, terminal: &str| {
            // Not on Windows: its console reads what a program gets as input, and may turn an
            // answer it does not know into typed text.
            if cfg!(not(windows)) {
                terminals.answer(task_id, terminal, "\x1b]7501;?\x1b\\");
            }
        }),
        runs: Arc::new(move |task_id: &str, terminal: &str| {
            stages.run.agent_runs(task_id, terminal)
        }),
        idle: Arc::new(move |task_id: &str, terminal: &str| {
            let Some(hooks) = hooks.upgrade() else {
                return;
            };
            if let Err(error) = hooks.status_idle(task_id, terminal) {
                eprintln!("Could not end the turn of {task_id}: {error}");
            }
        }),
    });
}

#[cfg(test)]
#[path = "program_status_tests.rs"]
mod tests;
