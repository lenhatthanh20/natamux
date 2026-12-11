//! Writing the open shells of a task to its file. A change only marks the task; one timer writes
//! every marked task WRITE_DELAY_MS later, off the timer thread (T-0438). A burst of bus events
//! (300 shells opening) made a folder scan and a file write each, inside the bus delivery.
//!
//! Lock order: `writing`, then `state`, then `pending`. `state` is never held for disk work.

use std::collections::HashSet;
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::open_shells::{OpenShells, State, key_of};
use super::screen_files::keep_screens;
use super::shell_files::{OpenShell, delete_open_shells, save_open_shells};
use crate::shared::scheduler::TimerId;

/// How long a change waits for more before the file is written. A kill of the daemon loses at
/// most this much; a stop writes at once.
pub const WRITE_DELAY_MS: u64 = 100;

/// The tasks whose file waits for a write, and the timer that writes them.
#[derive(Default)]
pub(super) struct Pending {
    tasks: HashSet<String>,
    timer: Option<TimerId>,
}

pub(super) fn lock_of<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl OpenShells {
    /// The task's list changed: its file is written soon. Nothing is written after `stop`.
    pub(super) fn write(&self, state: &State, task_id: &str) {
        if state.stopped {
            return;
        }
        let mut pending = lock_of(&self.pending);
        pending.tasks.insert(task_id.to_string());
        if pending.timer.is_some() {
            return;
        }
        let this = self.this.clone();
        pending.timer = Some(self.options.scheduler.after(WRITE_DELAY_MS, move || {
            let Some(shells) = this.upgrade() else {
                return;
            };
            // Disk work stays off the timer thread.
            shells.options.scheduler.off_thread(move || {
                if let Some(this) = this.upgrade() {
                    this.write_pending();
                }
            });
        }));
    }

    /// Writes the files of every marked task now. `stop` calls it, so the last state is on disk
    /// at shutdown.
    pub fn write_pending(&self) {
        let _writing = lock_of(&self.writing);
        let lists: Vec<(String, Vec<OpenShell>)> = {
            let state = self.lock();
            let mut pending = lock_of(&self.pending);
            // A timer still due finds nothing; a new change sets a new one.
            pending.timer = None;
            let tasks = std::mem::take(&mut pending.tasks);
            drop(pending);
            tasks
                .into_iter()
                .map(|task_id| {
                    let shells = shells_of(&state, &task_id);
                    (task_id, shells)
                })
                .collect()
        };
        for (task_id, shells) in lists {
            self.save(&task_id, &shells);
        }
    }

    /// A forgotten task waits for no write: its file is deleted.
    pub(super) fn drop_pending(&self, task_id: &str) {
        lock_of(&self.pending).tasks.remove(task_id);
    }

    fn save(&self, task_id: &str, shells: &[OpenShell]) {
        let data_dir = &self.options.data_dir;
        let names: Vec<&str> = shells.iter().map(|shell| shell.name.as_str()).collect();
        let _ = keep_screens(data_dir, task_id, &names);
        // The list is a convenience: a full disk must not break a shell.
        let _ = if shells.is_empty() {
            delete_open_shells(data_dir, task_id)
        } else if let Some(save) = &self.options.save {
            save(data_dir, task_id, shells)
        } else {
            save_open_shells(data_dir, task_id, shells)
        };
    }
}

/// The task's shells as the file has them, in the order of their names.
fn shells_of(state: &State, task_id: &str) -> Vec<OpenShell> {
    let mut shells: Vec<OpenShell> = state
        .entries
        .get(task_id)
        .into_iter()
        .flatten()
        .map(|(name, entry)| OpenShell {
            name: name.clone(),
            agent: entry.agent.clone(),
            session: entry.session.clone(),
            paused: state.paused.contains(&key_of(task_id, name)),
        })
        .collect();
    shells.sort_by_key(|shell| shell.name.parse::<u32>().unwrap_or(u32::MAX));
    shells
}
