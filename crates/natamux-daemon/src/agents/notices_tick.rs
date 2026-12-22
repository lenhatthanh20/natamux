//! The one-minute tick of the typing queue: a subtask that may be stalled sends no event, so its
//! parent is tried again as time passes (docs/design-delegation.md, section 3.8).

use std::sync::Arc;

use natamux_proto::events::task_event::StoredEvent;
use natamux_proto::tasks::task::Task;
use natamux_stages::notice_stalls::{
    StallClock, StallSettings, add_stalls, parents_to_check, runs_command,
};
use natamux_stages::notices::Owed;

use super::NoticeQueue;
use crate::projects::repos::Repos;
use crate::shared::jobs::{Clock, system_clock};

pub type StallsOf = dyn Fn(&Task) -> StallSettings + Send + Sync;

pub struct Stalls {
    /// The length of one minute, in ms: of the tick and of the settings.
    pub minute_ms: u64,
    /// Milliseconds since 1970, the clock of the events' `at`.
    pub now: Clock,
    pub settings_of: Arc<StallsOf>,
}

impl Stalls {
    /// The settings of each subtask's project, where 0 minutes is off.
    pub fn of_projects(repos: &Arc<Repos>, minute_ms: u64) -> Stalls {
        let repos = Arc::clone(repos);
        Stalls {
            minute_ms,
            now: system_clock(),
            settings_of: Arc::new(move |task: &Task| {
                let settings = repos.settings_of(task.repo.as_deref());
                let agents = &settings.agents;
                let command = runs_command(task, &settings.stages);
                StallSettings {
                    idle_minutes: agents.subtask_idle_minutes.filter(|minutes| *minutes > 0),
                    quiet_minutes: agents
                        .subtask_quiet_minutes
                        .filter(|minutes| *minutes > 0 && !command),
                    review: agents.subtask_review_notice,
                }
            }),
        }
    }
}

impl NoticeQueue {
    pub(super) fn arm(&self) {
        let Some(stalls) = &self.options.stalls else {
            return;
        };
        let scheduler = &self.options.scheduler;
        let mut state = self.state();
        if state.stopped {
            return;
        }
        let this = self.this.clone();
        state.tick = Some(scheduler.after(stalls.minute_ms, move || {
            if let Some(this) = this.upgrade() {
                this.tick();
            }
        }));
    }

    fn tick(&self) {
        let this = self.this.clone();
        self.options.scheduler.off_thread(move || {
            if let Some(this) = this.upgrade() {
                this.check_stalls();
            }
        });
        self.arm();
    }

    fn check_stalls(&self) {
        let Some(stalls) = &self.options.stalls else {
            return;
        };
        let settings = |task: &Task| (stalls.settings_of)(task);
        for parent in parents_to_check(&self.options.tasks.tasks(), &settings) {
            self.try_for(&parent);
        }
    }

    pub(super) fn add_stalls(
        &self,
        owed: &mut Owed,
        events: &[StoredEvent],
        subtasks: &[(Task, Vec<StoredEvent>)],
    ) {
        let Some(stalls) = &self.options.stalls else {
            return;
        };
        let clock = StallClock {
            now_ms: (stalls.now)(),
            minute_ms: stalls.minute_ms,
        };
        let settings = |task: &Task| (stalls.settings_of)(task);
        add_stalls(owed, events, subtasks, clock, &settings);
    }
}

#[cfg(test)]
#[path = "notices_tick_tests.rs"]
mod tests;
