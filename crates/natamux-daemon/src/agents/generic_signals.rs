//! `generic-signals.ts`: what any agent in a task's first terminal tells by its output alone:
//! - output is a sign of life, so a running task does not look quiet while it prints;
//! - the terminal bell, which many command line tools ring when they wait for the user, moves a
//!   running task to needs input. Agents with hooks are left to their hooks;
//! - a shell that cannot find the agent fails the task;
//! - an agent that shows its sign-in screen moves the task to needs input: it waits for the user,
//!   and no hook runs before the login;
//! - an agent that ends with an error right after its start, before it reported, fails the task,
//!   or asks the owner when it was restored in its shell after a restart;
//! - an agent that ends with an error later fails the stage it leaves (`agent_exit`).
//!
//! `on_output` runs on the terminal's output path, so it only takes a lock on a small map, checks
//! the clock and looks for the bell. The work on the task store goes over a channel to one thread.

use std::collections::HashMap;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use natamux_agents::custom::agent_kind;

use self::launch_watch::{LaunchWatch, Launches};
use self::signal_worker::Worker;
use super::failure_cause::ResetOf;
use super::launch_text::BellScan;
use super::program_status::ProgramStatuses;
use super::runner::AgentLaunch;
use crate::shared::jobs::{Clock, system_clock};
use crate::tasks::service::TaskService;
use crate::terminals::limits::MAIN_TERMINAL;

/// Agents whose hooks tell when they wait for the user. Copilot's hooks may be off until its
/// folder is trusted, and Qwen Code's until the user approved them, and Cursor's and Droid's have
/// no such hook, so the bell still counts for them, and for every agent followed by its terminal
/// only.
const AGENTS_WITH_HOOKS: [&str; 4] = ["claude-code", "codex", "gemini", "opencode"];

/// Whether the hooks of an agent tell when it works and when it waits. A custom agent counts by
/// its base.
pub(super) fn has_hooks(agent: &str) -> bool {
    AGENTS_WITH_HOOKS.contains(&agent_kind(agent).as_str())
}

/// Output comes in many small pieces. Looking at the task for each would read its file each time.
const LOOK_EVERY_MS: i64 = 10_000;
/// Some agents ring the bell as they start (GitHub Copilot does); that is not a question.
pub const START_BELL_MS: i64 = 15_000;
/// How long after a start the terminal is read for a shell that cannot find the agent, a sign-in
/// screen, or an agent that ended. As long as the launch grace of a shell: an agent installed
/// with npm can take more than 15 s to show its first screen on a cold start.
pub const LAUNCH_WATCH_MS: i64 = 30_000;

#[derive(Default)]
struct Watching {
    last_look: HashMap<String, i64>,
    /// Its own clock: output just before a bell must not hide it.
    last_bell: HashMap<String, i64>,
    /// Where the output of each task's first terminal stands in an OSC sequence.
    bell_scans: HashMap<String, BellScan>,
    launches: Launches,
}

impl Watching {
    /// Whether a chunk of the first terminal sends a look job, and if it looks for a bell. A
    /// program that rings on every line would send a job, and a read of the task, per chunk.
    fn look_for(&mut self, task_id: &str, bell: bool, now: i64) -> Option<bool> {
        let due = |looks: &HashMap<String, i64>| {
            looks
                .get(task_id)
                .is_none_or(|last| now - last >= LOOK_EVERY_MS)
        };
        let bell = bell && due(&self.last_bell);
        if !bell && !due(&self.last_look) {
            return None;
        }
        if bell {
            self.last_bell.insert(task_id.to_string(), now);
        }
        self.last_look.insert(task_id.to_string(), now);
        Some(bell)
    }
}

/// Work for the signals thread.
enum Job {
    Look {
        task_id: String,
        terminal: String,
        bell: bool,
        now: i64,
    },
    Failed {
        task_id: String,
        launch: AgentLaunch,
        /// When the launch was, so an agent that reported since is left alone.
        at: i64,
        line: String,
    },
    SignIn {
        task_id: String,
        launch: AgentLaunch,
        line: String,
    },
    Ended {
        task_id: String,
        launch: AgentLaunch,
        /// When the launch was, so an agent that reported since is left alone.
        at: i64,
        line: Option<String>,
        code: Option<i64>,
        /// The last lines its terminal showed.
        output: Option<String>,
    },
    Exited {
        task_id: String,
        launch: AgentLaunch,
        code: i64,
        output: Option<String>,
    },
    /// Answered when every job before it is done.
    Barrier(Sender<()>),
}

pub struct GenericSignals {
    now: Clock,
    windows: bool,
    watching: Mutex<Watching>,
    jobs: Mutex<Sender<Job>>,
    resets: Arc<OnceLock<ResetOf>>,
    statuses: Arc<ProgramStatuses>,
}

impl GenericSignals {
    /// `now`: milliseconds; the system clock by default.
    pub fn new(tasks: TaskService, now: Option<Clock>) -> GenericSignals {
        GenericSignals::with_platform(tasks, now, cfg!(windows))
    }

    /// As `new`, for the launch lines of Windows or not.
    pub fn with_platform(tasks: TaskService, now: Option<Clock>, windows: bool) -> GenericSignals {
        let (sender, receiver) = channel::<Job>();
        let resets: Arc<OnceLock<ResetOf>> = Arc::default();
        let work = Worker {
            tasks,
            resets: Arc::clone(&resets),
        };
        // Ends when the service is dropped: the channel closes. If no thread can be made, jobs
        // are dropped and the signals are lost, which only costs the sign of life.
        let _ = std::thread::Builder::new()
            .name("generic-signals".into())
            .spawn(move || {
                for job in receiver {
                    work.run(job);
                }
            });
        GenericSignals {
            now: now.unwrap_or_else(system_clock),
            windows,
            watching: Mutex::new(Watching::default()),
            jobs: Mutex::new(sender),
            resets,
            statuses: Arc::default(),
        }
    }

    /// Where the reset time of an agent's plan limit is asked. Set once, at the daemon's start: the
    /// plan limits are read by a service made later.
    pub fn read_resets(&self, reset_of: ResetOf) {
        let _ = self.resets.set(reset_of);
    }

    /// What Claude Code says of itself in its terminals.
    pub fn statuses(&self) -> &Arc<ProgramStatuses> {
        &self.statuses
    }

    fn send(&self, job: Job) {
        let jobs = self.jobs.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = jobs.send(job);
    }

    /// Waits until the jobs sent so far are done. For tests.
    pub fn settle(&self) {
        let (done, wait) = channel();
        self.send(Job::Barrier(done));
        let _ = wait.recv();
    }

    fn watching(&self) -> MutexGuard<'_, Watching> {
        self.watching.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reads the terminal of an agent that just started, for a shell that does not know it.
    pub fn watch_launch(&self, launch: &AgentLaunch) {
        let watch = LaunchWatch::new(launch.clone(), (self.now)(), self.windows);
        self.watching().launches.insert(watch);
        self.statuses.note_launch(launch);
    }

    /// The shell of a terminal closed: no agent is left there to watch.
    pub fn shell_closed(&self, task_id: &str, terminal: &str) {
        self.watching().launches.drop_watch(task_id, terminal);
        self.statuses.forget(task_id, terminal);
    }

    pub fn on_output(&self, task_id: &str, terminal: &str, data: &[u8]) {
        let now = (self.now)();
        if let Some(job) = self.check_launch(task_id, terminal, data, now) {
            self.send(job);
        }
        self.statuses.on_output(task_id, terminal, data);
        if terminal != MAIN_TERMINAL {
            return;
        }
        let look = {
            let mut watching = self.watching.lock().unwrap_or_else(PoisonError::into_inner);
            // No new key per chunk: this runs on the output path.
            let rang = match watching.bell_scans.get_mut(task_id) {
                Some(scan) => scan.rings(data),
                None => {
                    let mut scan = BellScan::default();
                    let rang = scan.rings(data);
                    watching.bell_scans.insert(task_id.to_string(), scan);
                    rang
                }
            };
            watching.look_for(task_id, rang, now)
        };
        let Some(bell) = look else {
            return;
        };
        self.send(Job::Look {
            task_id: task_id.to_string(),
            terminal: terminal.to_string(),
            bell,
            now,
        });
    }

    /// A shell that cannot find the agent prints so at once, and an agent with no login shows
    /// its sign-in screen or ends. The stage would wait for an agent that never came, so the
    /// task fails, or waits for the user, with the words seen and what to do.
    fn check_launch(&self, task_id: &str, terminal: &str, data: &[u8], now: i64) -> Option<Job> {
        // Out of the map while the chunk is read: the text work takes no lock.
        let mut watch = self.watching().launches.take(task_id, terminal)?;
        let seen = if now - watch.at > LAUNCH_WATCH_MS {
            watch.read_end(data)
        } else {
            watch.read(data)
        };
        if seen.is_none() {
            self.watching().launches.put_back(watch);
        }
        seen.flatten()
    }
}

#[path = "launch_watch.rs"]
mod launch_watch;
#[path = "signal_worker.rs"]
mod signal_worker;

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_000_000;

    #[test]
    fn many_bells_of_a_task_send_one_look_per_look_time() {
        let mut watching = Watching::default();
        assert_eq!(watching.look_for("T-1", true, NOW), Some(true));
        for later in [1, 500, LOOK_EVERY_MS - 1] {
            assert_eq!(watching.look_for("T-1", true, NOW + later), None);
        }
        assert_eq!(
            watching.look_for("T-1", true, NOW + LOOK_EVERY_MS),
            Some(true)
        );
    }

    #[test]
    fn bells_of_two_tasks_send_a_look_each() {
        let mut watching = Watching::default();
        assert_eq!(watching.look_for("T-1", true, NOW), Some(true));
        assert_eq!(watching.look_for("T-2", true, NOW), Some(true));
    }

    #[test]
    fn output_just_before_a_bell_does_not_hide_it() {
        let mut watching = Watching::default();
        assert_eq!(watching.look_for("T-1", false, NOW), Some(false));
        assert_eq!(watching.look_for("T-1", false, NOW + 1), None);
        assert_eq!(watching.look_for("T-1", true, NOW + 2), Some(true));
    }

    #[test]
    fn a_held_back_bell_still_counts_as_output_when_a_look_is_due() {
        let mut watching = Watching::default();
        watching.last_bell.insert("T-1".to_string(), NOW);
        assert_eq!(watching.look_for("T-1", true, NOW + 1), Some(false));
    }
}
