//! `--count-draws`: counts the window's draws and prints them once a second, so CI can measure
//! what motion costs (`scripts/motion-cost.sh`). Unlike the perf overlay, it forces no frame.
//! `--open-task` opens a task for the same measure, with no shot: motion and the clock run.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use gpui::{App, AppContext as _, WindowHandle};

use crate::app::options::Options;
use crate::app::window::Root;
use crate::components::motion_rules::Moving;

/// What `--count-draws` prints.
static DRAWS: AtomicU64 = AtomicU64::new(0);
/// What `take` gives: a count of its own, so `--count-draws` and `--gate2` do not reset each
/// other's.
static TAKEN: AtomicU64 = AtomicU64::new(0);

/// Set by `start`: the causes cost one relaxed load while `--count-draws` is off.
static CAUSES_ON: AtomicBool = AtomicBool::new(false);
/// Motion wakes that notified a view, in all and per kind (the order of `Moving::ALL`).
static WAKES: AtomicU64 = AtomicU64::new(0);
static KIND_WAKES: [AtomicU64; 3] = [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)];
/// Views those wakes notified.
static VIEWS: AtomicU64 = AtomicU64::new(0);

/// How long `--open-task` waits for the dashboard to list the task.
const TASK_WAIT: Duration = Duration::from_secs(15);
const TASK_LOOK_EVERY: Duration = Duration::from_millis(100);

/// `Root` is not a cached view, so it renders once per window draw.
pub fn count() {
    DRAWS.fetch_add(1, Ordering::Relaxed);
    TAKEN.fetch_add(1, Ordering::Relaxed);
}

/// The draws since the last call, for `--gate2`'s hidden phase.
pub fn take() -> u64 {
    TAKEN.swap(0, Ordering::Relaxed)
}

/// The draws since the last print.
fn printed() -> u64 {
    DRAWS.swap(0, Ordering::Relaxed)
}

/// One motion wake: the kinds that changed and the views it notified.
pub fn motion_wake(kinds: &[Moving], views: usize) {
    // A wake that finds no view draws nothing, so it is no cause.
    if views == 0 || !CAUSES_ON.load(Ordering::Relaxed) {
        return;
    }
    WAKES.fetch_add(1, Ordering::Relaxed);
    VIEWS.fetch_add(u64::try_from(views).unwrap_or(u64::MAX), Ordering::Relaxed);
    for kind in kinds {
        if let Some(at) = Moving::ALL.iter().position(|all| all == kind) {
            KIND_WAKES[at].fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// The causes line. A wake draws the window at most once, so the draws no wake asked for are
/// `other`: a resize, an input, data or a terminal.
fn causes_line(draws: u64, wakes: u64, kinds: [u64; 3], views: u64) -> String {
    let other = draws.saturating_sub(wakes);
    format!(
        "draw-causes motion_wakes={wakes} beat={} spin={} pulse={} views={views} other={other}",
        kinds[0], kinds[1], kinds[2]
    )
}

/// Prints the causes of the last second. On stderr, so the stdout lines stay `draws <n> ...`.
fn print_causes(draws: u64) {
    let kinds = [0, 1, 2].map(|at| KIND_WAKES[at].swap(0, Ordering::Relaxed));
    let wakes = WAKES.swap(0, Ordering::Relaxed);
    let views = VIEWS.swap(0, Ordering::Relaxed);
    eprintln!("{}", causes_line(draws, wakes, kinds, views));
}

/// Prints `draws <n> active <true|false>` once a second, and the causes line on stderr.
pub fn start(handle: WindowHandle<Root>, cx: &mut App) {
    CAUSES_ON.store(true, Ordering::Relaxed);
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let draws = printed();
            let active = cx
                .update_window(handle.into(), |_, window, _| window.is_window_active())
                .unwrap_or(false);
            println!("draws {draws} active {active}");
            print_causes(draws);
        }
    })
    .detach();
}

/// `--open-task`: opens the task once the dashboard has it. A task it never lists only prints a
/// line on stderr: the app goes on, and `motion-cost.sh` fails on that line.
pub fn open_task(handle: WindowHandle<Root>, task_id: String, cx: &mut App) {
    cx.spawn(async move |cx| {
        let started = Instant::now();
        while started.elapsed() < TASK_WAIT {
            let opened = handle.update(cx, |root, _, cx| {
                let dashboard = root.dashboard().clone();
                let known = dashboard.read(cx).data.task(&task_id).is_some();
                if known {
                    dashboard.update(cx, |dashboard, cx| dashboard.open(&task_id, cx));
                }
                known
            });
            if opened.unwrap_or(true) {
                return;
            }
            cx.background_executor().timer(TASK_LOOK_EVERY).await;
        }
        eprintln!("open-task: the dashboard has no task {task_id}");
    })
    .detach();
}

/// `--hold-seconds`: closes the window (smoke) or quits the app after that time.
pub fn hold(options: &Options, window: WindowHandle<Root>, cx: &mut App) {
    let Some(seconds) = options.hold_seconds else {
        return;
    };
    let smoke_window = options.smoke.then_some(window);
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_secs(seconds))
            .await;
        cx.update(|cx| {
            if let Some(window) = smoke_window {
                let _ = window.update(cx, |_, window, _| window.remove_window());
            } else {
                cx.quit();
            }
        });
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    // Review of T-0210: one counter for both made `--gate2 --count-draws` report about 1/20 of
    // the draws. Window tests may draw meanwhile, so the counts are at least, not exactly.
    #[test]
    fn the_printer_and_take_do_not_reset_each_other() {
        count();
        count();
        assert!(printed() >= 2);
        assert!(take() >= 2);
        count();
        count();
        assert!(take() >= 2);
        assert!(printed() >= 2);
    }

    #[test]
    fn the_causes_line_counts_motion_and_other_draws() {
        let line = causes_line(10, 4, [2, 1, 1], 6);
        assert_eq!(
            line,
            "draw-causes motion_wakes=4 beat=2 spin=1 pulse=1 views=6 other=6"
        );
        // More wakes than draws (one draw covers two wakes) never goes below zero.
        assert!(causes_line(1, 3, [3, 0, 0], 3).ends_with("other=0"));
    }

    #[test]
    fn motion_wakes_are_not_counted_while_the_mode_is_off() {
        motion_wake(&[Moving::Beat], 2);
        assert_eq!(WAKES.load(Ordering::Relaxed), 0);
        assert_eq!(VIEWS.load(Ordering::Relaxed), 0);
    }
}
