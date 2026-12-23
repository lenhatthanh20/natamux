//! Privacy work at daemon start. Before the tasks load: finish deletes a crash cut short, and
//! tighten files an older version wrote wider than only the user. After the start: the daily jobs.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use natamux_core::workspaces::private_dir::{private_dir, private_file};
use natamux_store::task_index::TaskIndex;

use crate::http::server::AppState;
use crate::privacy::{audit, retention, support_bundle};
use crate::shared::scheduler::Scheduler;
use crate::tasks::purge::sweep_orphans;
use crate::workspaces::remove_merged;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;

/// Once the daemon serves: retention, and the workspaces of merged tasks (both now and every
/// 24 h). The audit log keeps its own cap: a write past it starts a new file.
pub fn after_start(state: &Arc<AppState>) {
    support_bundle::mark_start();
    every_day(&state.scheduler, 0, state, |state| {
        retention::run_daily(state);
        remove_merged::run_daily(state);
    });
}

/// Runs `run` after `delay` milliseconds and then every 24 h, until the scheduler stops or `owner`
/// is gone. Each run has a thread of its own that ends with it: a thread that sleeps until the next
/// day outlives a stopped daemon, and the tests start hundreds of daemons in one process.
fn every_day<T: Send + Sync + 'static>(
    scheduler: &Arc<Scheduler>,
    delay: u64,
    owner: &Arc<T>,
    run: fn(&T),
) {
    let (timers, weak) = (Arc::downgrade(scheduler), Arc::downgrade(owner));
    scheduler.after(delay, move || {
        let (Some(scheduler), Some(owner)) = (timers.upgrade(), weak.upgrade()) else {
            return;
        };
        // First, so a run that cannot start does not end the days after it.
        every_day(&scheduler, DAY_MS, &owner, run);
        scheduler.off_thread(move || run(&owner));
    });
}

/// A failed sweep is logged and the start goes on: the task files are still the source of truth.
pub fn prepare(data_dir: &Path, worktrees_dir: &Path, index: &mut TaskIndex) {
    tighten_modes(data_dir, worktrees_dir);
    match sweep_orphans(data_dir, index) {
        Ok(cleaned) if !cleaned.is_empty() => {
            eprintln!("Removed the files of deleted tasks: {}", cleaned.join(", "));
            for id in &cleaned {
                audit::write(data_dir, "task.purge", id, "ok");
            }
        }
        Ok(_) => {}
        Err(error) => eprintln!("Could not finish the delete of old tasks: {error}"),
    }
}

/// Files 0600 and folders 0700 in the top two levels of the data folder. The worktrees are the
/// user's code, not Natamux data, so they keep their modes. Links are never followed, and a
/// chmod that fails is ignored, as for the token file.
pub fn tighten_modes(data_dir: &Path, worktrees_dir: &Path) {
    let _ = private_dir(data_dir);
    for entry in children(data_dir) {
        if entry == worktrees_dir {
            continue;
        }
        if tighten(&entry) {
            for inner in children(&entry) {
                tighten(&inner);
            }
        }
    }
}

// True for a folder, so its children are looked at too.
fn tighten(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    if meta.is_dir() {
        let _ = private_dir(path);
        return true;
    }
    if meta.is_file() {
        let _ = private_file(path);
    }
    false
}

fn children(folder: &Path) -> Vec<std::path::PathBuf> {
    fs::read_dir(folder)
        .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::{Duration, Instant};

    use super::*;

    fn count(runs: &AtomicU32) {
        runs.fetch_add(1, Ordering::SeqCst);
    }

    fn until(done: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(5);
        while !done() {
            assert!(Instant::now() < end, "not done in 5 seconds");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_daily_job_runs_now_and_every_24_h_and_does_not_keep_the_daemon() {
        let scheduler = Scheduler::manual();
        let runs = Arc::new(AtomicU32::new(0));
        every_day(&scheduler, 0, &runs, count);
        scheduler.advance(DAY_MS - 1);
        assert_eq!(runs.load(Ordering::SeqCst), 1);
        scheduler.advance(1);
        assert_eq!(runs.load(Ordering::SeqCst), 2);
        scheduler.advance(2 * DAY_MS);
        assert_eq!(runs.load(Ordering::SeqCst), 4);
        assert_eq!(Arc::strong_count(&runs), 1);
    }

    // Regression: each daily job kept a thread asleep for 24 h, also after its daemon had stopped,
    // until the tests on macOS could start no more threads. Such a thread holds a weak reference.
    #[test]
    fn a_stopped_daemon_leaves_no_thread_of_a_daily_job() {
        let scheduler = Scheduler::real();
        let runs = Arc::new(AtomicU32::new(0));
        every_day(&scheduler, 0, &runs, count);
        until(|| runs.load(Ordering::SeqCst) == 1);
        scheduler.stop();
        until(|| Arc::weak_count(&runs) == 0 && Arc::strong_count(&runs) == 1);
    }
}
