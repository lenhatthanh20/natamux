//! The flows of `--bench-flows`, in the order they run. The event flows run with `--bench-tasks`
//! tasks (200), the board with 300 Done tasks more, and the palette with 1,000 tasks. The big
//! views (`flow_bench_big.rs`) run last.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use gpui::{App, AsyncApp, Focusable as _, Keystroke, Window, WindowHandle};

use super::super::fake_daemon;
use super::super::view_state::Layout;
use super::super::window::Root;
use super::{
    MANY_RUNS, POLL, RUNS, SETTLE, WAIT_FOR_TASKS, any_frame, drawn_when, in_window, note, record,
    sleep, time_runs, time_runs_n,
};
use crate::palette::palette_layer::PaletteLayer;
use crate::palette::palette_rows::PaletteMode;
use crate::perf::{draws, overlay, stats};
use crate::workspaces::wrap_up_rules::is_finished_state;

/// The report's "30 agents working", and their events a second in all.
const AGENTS: usize = 30;
const AGENT_EVENTS_PER_SECOND: u32 = 60;
const AGENTS_FOR: Duration = Duration::from_secs(10);
/// The draws of a quiet window are counted this long first, and taken off the agents' draws.
const QUIET_FOR: Duration = Duration::from_secs(2);
const PALETTE_TASKS: usize = 1_000;
const BOARD_DONE: usize = 300;
/// What the palette's query grows to, a key at a time.
const QUERY: &str = "bench";
const PANES: usize = 6;
/// The panes connect and draw their first screen within this.
const PANES_OPEN: Duration = Duration::from_millis(1500);
/// The `--bench-tasks` count of the extra task switch run: its rows have `_1000` in the name.
const SWITCH_TASKS: usize = 1_000;

#[path = "flow_bench_input.rs"]
mod input;
#[path = "flow_bench_motion.rs"]
mod motion;
#[path = "flow_bench_owner.rs"]
mod owner;
#[path = "flow_bench_resize.rs"]
mod resize;
#[path = "flow_bench_shell.rs"]
mod shell;
#[path = "flow_bench_term.rs"]
mod term;

pub(super) async fn all(
    handle: WindowHandle<Root>,
    tasks: usize,
    only: Option<&str>,
    repeat: usize,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    wait_for_tasks(handle, cx).await?;
    fake_daemon::shared().grow_tasks(tasks, 0);
    // An inactive window draws at most 30 frames a second (gate 2).
    in_window(handle, cx, |window, _| window.activate_window())?;
    sleep(Duration::from_secs(1), cx).await;
    // `--bench-only`: one flow alone, for a profiler or a run of its own (options.rs checks the
    // name). `tasks` stays out of those lines, so perf-check.py does not mix task counts.
    if only == Some("resize") {
        note("resize", resize::resize(handle, repeat, extra, cx).await);
        return Ok(());
    }
    let suffix = if tasks == SWITCH_TASKS { "_1000" } else { "" };
    if only == Some("task_switch") {
        note("task switch", task_switch(handle, suffix, cx).await);
        return Ok(());
    }
    extra.insert("tasks".into(), tasks as f64);
    note("task switch", task_switch(handle, suffix, cx).await);
    note("event to row", event_to_row(handle, cx).await);
    note("event UI time", event_ui(handle, extra, cx).await);
    note("diff click", diff_click(handle, cx).await);
    note("resize", resize::resize(handle, 1, extra, cx).await);
    // The board first: its open columns keep the tasks of the event flows, as a busy day has.
    fake_daemon::shared().grow_tasks(tasks + BOARD_DONE, BOARD_DONE);
    sleep(Duration::from_secs(1), cx).await;
    note("board", board(handle, cx).await);
    note("board select", board_select(handle, cx).await);
    // The palette over the table, as in the first runs of this bench.
    handle.update(cx, |root, _, cx| {
        root.dashboard()
            .update(cx, |dashboard, cx| dashboard.set_layout(Layout::Table, cx));
    })?;
    fake_daemon::shared().grow_tasks(PALETTE_TASKS, 0);
    sleep(Duration::from_secs(1), cx).await;
    note("palette", palette(handle, cx).await);
    note("editor typing", super::big::editor_type(handle, cx).await);
    note("diff open", super::big::diff_open(handle, cx).await);
    super::note_rss(extra, cx).await;
    note("terminal flood", term::flood(handle, extra, cx).await);
    let idle = term::key(handle, "terminal_key", false, extra, cx).await;
    note("terminal key", idle);
    let flooding = term::key(handle, "terminal_key_flood", true, extra, cx).await;
    note("terminal key in a flood", flooding);
    note(
        "terminal memory",
        term::memory(handle, true, extra, cx).await,
    );
    let empty = term::memory(handle, false, extra, cx).await;
    note("terminal memory, empty screens", empty);
    // The flows of the fourth round run last: they load histories, a 50,000-line file and long
    // lists, and the rows above must keep the meaning they had before. The diff update needs
    // the diff of "diff open"; the file tree leaves its panel open.
    note("terminal grid", term::grid(handle, cx).await);
    note("resize full", resize::resize_full(handle, extra, cx).await);
    let typing_big = super::big::editor_type_50000(handle, cx).await;
    note("editor typing 50000", typing_big);
    note(
        "diff update",
        super::big::diff_update(handle, extra, cx).await,
    );
    note("changes pick", super::big::changes_pick(handle, cx).await);
    note("file tree", super::big::file_tree(handle, cx).await);
    owner::owner_flows(handle, extra, cx).await;
    // The owner's-scale flows (T-0438) set their own sizes: they run after the rows above.
    note("owner scale", shell::owner_scale(handle, extra, cx).await);
    note(
        "sidebar key",
        super::big::sidebar_key_move(handle, extra, cx).await,
    );
    Ok(())
}

async fn wait_for_tasks(handle: WindowHandle<Root>, cx: &mut AsyncApp) -> Result<()> {
    let started = Instant::now();
    while handle.update(cx, |root, _, cx| {
        root.dashboard().read(cx).data.tasks.is_empty()
    })? {
        if started.elapsed() > WAIT_FOR_TASKS {
            return Err(anyhow!("the fake daemon's tasks never came"));
        }
        sleep(POLL, cx).await;
    }
    Ok(())
}

/// Task switch: `dashboard.open` to the end of the first frame drawn once the workspace has the
/// task's change list. "Seen": two tasks opened in turn, both open before; "unseen": a task never
/// open before. The git banner and the details have no state a bench can read, so only the
/// change list counts. `suffix` goes into the row names: `_1000` with `SWITCH_TASKS` tasks,
/// `_3000x50` in the owner's-scale run.
async fn task_switch(handle: WindowHandle<Root>, suffix: &str, cx: &mut AsyncApp) -> Result<()> {
    let ids = handle.update(cx, |root, _, cx| {
        let tasks = &root.dashboard().read(cx).data.tasks;
        let open = tasks
            .iter()
            .filter(|task| task.workspace.is_some() && !is_finished_state(task.state));
        open.map(|task| task.id.clone()).collect::<Vec<_>>()
    })?;
    // One task more than the runs: the warm-up run opens one of its own.
    if ids.len() < RUNS + 3 {
        return Err(anyhow!("only {} tasks have a workspace", ids.len()));
    }
    for id in &ids[..2] {
        open(handle, id, cx)?;
        sleep(SETTLE, cx).await;
    }
    let workspace = handle.update(cx, |root, _, _| root.workspace_view().clone())?;
    let flows = [
        (format!("task_switch_seen{suffix}"), None),
        (format!("task_switch_unseen{suffix}"), Some(2)),
    ];
    for (flow, first) in flows {
        let ids = ids.clone();
        let workspace = workspace.clone();
        // Counted by calls, not by the run index: the warm-up and run 0 must open other tasks.
        let mut turn = 0;
        time_runs(
            &flow,
            handle,
            cx,
            move |_, root, _, cx| {
                // Each run switches from the task open before, so the view reads again.
                let id = first.map_or(turn % 2, |first| first + turn);
                turn += 1;
                root.dashboard()
                    .update(cx, |dashboard, cx| dashboard.open(&ids[id], cx));
            },
            |_| {
                let workspace = workspace.clone();
                Box::new(move |_: &mut Window, cx: &mut App| {
                    workspace.read(cx).current_changes().is_some()
                })
            },
        )
        .await?;
    }
    back(handle, cx)
}

/// Event to redrawn row: a task change pushed into the fake's feed, to the end of the first
/// frame drawn once the dashboard has it. The table shows All tasks.
async fn event_to_row(handle: WindowHandle<Root>, cx: &mut AsyncApp) -> Result<()> {
    back(handle, cx)?;
    let (id, dashboard) = handle.update(cx, |root, _, cx| {
        let dashboard = root.dashboard().clone();
        let tasks = &dashboard.read(cx).data.tasks;
        let id = tasks.first().map(|task| task.id.clone());
        (id, dashboard)
    })?;
    let id = id.ok_or_else(|| anyhow!("the list is empty"))?;
    // Run 0 is the warm-up: it is not kept.
    for index in 0..=MANY_RUNS {
        let title = format!("Bench row change {index}");
        let started = Instant::now();
        if !fake_daemon::shared().touch_task(&id, &title) {
            return Err(anyhow!("the fake has no task {id}"));
        }
        let (dashboard, id) = (dashboard.clone(), id.clone());
        let (_, drawn) = drawn_when(handle, cx, move |_, cx| {
            let task = dashboard.read(cx).data.task(&id).cloned();
            task.is_some_and(|task| task.title == title)
        })
        .await?;
        if index > 0 {
            record("event_to_row", drawn.saturating_duration_since(started), cx);
        }
        sleep(SETTLE, cx).await;
    }
    Ok(())
}

/// UI-thread time per dashboard event: `Dashboard::watch` times each `apply` and the observers
/// it wakes while 30 fake agents send events. Draws per event: the window's draws in that time,
/// less those of the quiet window before, over the events.
async fn event_ui(
    handle: WindowHandle<Root>,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    back(handle, cx)?;
    sleep(SETTLE, cx).await;
    draws::take();
    sleep(QUIET_FOR, cx).await;
    let quiet = draws::take() as f64 / QUIET_FOR.as_secs_f64();
    let before = event_count(cx);
    stats::time_events(true);
    let fake = fake_daemon::shared();
    let agents = fake.start_agents(AGENTS, AGENT_EVENTS_PER_SECOND);
    sleep(AGENTS_FOR, cx).await;
    drop(agents);
    // The last events still in the feed are timed too.
    sleep(SETTLE, cx).await;
    stats::time_events(false);
    let drawn = draws::take() as f64 - quiet * (AGENTS_FOR + SETTLE).as_secs_f64();
    let events = event_count(cx).saturating_sub(before);
    if events == 0 {
        return Err(anyhow!("no dashboard event came from the fake agents"));
    }
    let per_event = drawn.max(0.) / events as f64;
    extra.insert("event_draws_per_event".into(), per_event);
    Ok(())
}

fn event_count(cx: &mut AsyncApp) -> usize {
    cx.update(|cx| {
        let flows = &cx.global::<overlay::Perf>().stats.flows;
        flows.get(super::EVENT_UI).map_or(0, Vec::len)
    })
}

/// Click to diff: a file picked in the Changes tab, to the end of the first frame drawn with
/// its diff shown (no wait for a language parse).
async fn diff_click(handle: WindowHandle<Root>, cx: &mut AsyncApp) -> Result<()> {
    let fake = fake_daemon::shared();
    let ids = handle.update(cx, |root, _, cx| {
        let tasks = &root.dashboard().read(cx).data.tasks;
        tasks.iter().map(|task| task.id.clone()).collect::<Vec<_>>()
    })?;
    let (id, paths) = ids
        .into_iter()
        .find_map(|id| {
            let list = fake.list_changes(&id, false).ok()?;
            let paths: Vec<String> = list.into_iter().map(|entry| entry.path).collect();
            (paths.len() >= 2).then_some((id, paths))
        })
        .ok_or_else(|| anyhow!("no fake task has two changed files"))?;
    handle.update(cx, |root, _, cx| {
        root.dashboard()
            .update(cx, |dashboard, cx| dashboard.open_changes(&id, false, cx));
    })?;
    sleep(Duration::from_secs(1), cx).await;
    let changes = handle.update(cx, |root, _, cx| {
        root.workspace_view().read(cx).changes_view().clone()
    })?;
    let (shown_paths, shown_view) = (paths.clone(), changes.clone());
    // Another file each time, counted by calls: a pick of the shown file reads nothing, and the
    // warm-up run repeats the index of run 0.
    let turn = Rc::new(Cell::new(0));
    let picked = Rc::clone(&turn);
    time_runs_n(
        MANY_RUNS,
        "diff_click",
        handle,
        cx,
        move |_, _, window, cx| {
            picked.set(picked.get() + 1);
            let path = &paths[picked.get() % paths.len()];
            changes.update(cx, |changes, cx| changes.shot_change(path, 0, window, cx));
        },
        move |_| {
            let path = shown_paths[turn.get() % shown_paths.len()].clone();
            let view = shown_view.clone();
            Box::new(move |_: &mut Window, cx: &mut App| view.read(cx).shot_shown(&path, cx))
        },
    )
    .await?;
    back(handle, cx)
}

/// The perf overlay's frame clock, as Tools > Toggle Perf Overlay starts it, with new samples.
fn overlay_on(on: bool, handle: WindowHandle<Root>, cx: &mut AsyncApp) -> Result<()> {
    cx.update(|cx| {
        let perf = cx.global_mut::<overlay::Perf>();
        perf.enabled = on;
        perf.stats.next_part();
    });
    in_window(handle, cx, |window, _| overlay::watch_frames(window))?;
    handle.update(cx, |root, _, cx| root.follow_overlay(cx))
}

/// Palette with 1,000 tasks: the query set a key at a time, to the end of the next frame drawn.
/// The rows follow the query in the same update.
async fn palette(handle: WindowHandle<Root>, cx: &mut AsyncApp) -> Result<()> {
    handle.update(cx, |root, window, cx| {
        PaletteLayer::open(root.dashboard(), PaletteMode::Jump, None, window, cx);
    })?;
    sleep(SETTLE, cx).await;
    time_runs(
        "palette_key",
        handle,
        cx,
        |index, _, window, cx| {
            let typed = &QUERY[..(index + 1).min(QUERY.len())];
            PaletteLayer::set_query(typed, window, cx);
        },
        any_frame,
    )
    .await?;
    let escape = Keystroke::parse("escape").map_err(|error| anyhow!("{error}"))?;
    in_window(handle, cx, |window, cx| {
        window.dispatch_keystroke(escape, cx);
    })
}

/// Board with 300 Done tasks: the board told to draw again, and the main-thread time of the
/// frame that draws it (frame start to the end of its draw).
async fn board(handle: WindowHandle<Root>, cx: &mut AsyncApp) -> Result<()> {
    let board = handle.update(cx, |root, _, cx| {
        root.dashboard().update(cx, |dashboard, cx| {
            dashboard.set_layout(Layout::Board, cx);
            if !dashboard.view().show_finished {
                dashboard.toggle_show_finished(cx);
            }
        });
        root.task_view().read(cx).board().clone()
    })?;
    sleep(Duration::from_secs(1), cx).await;
    for run in 0..=MANY_RUNS {
        handle.update(cx, |_, _, cx| board.update(cx, |_, cx| cx.notify()))?;
        let (start, drawn) = drawn_when(handle, cx, |_, _| true).await?;
        if run > 0 {
            record("board_frame", drawn.saturating_duration_since(start), cx);
        }
        sleep(SETTLE, cx).await;
    }
    Ok(())
}

/// The board's selection moved one card by the Down key, through the keymap and the board's
/// action, to the end of the frame that draws it (frame start to the end of its draw). Runs
/// after `board`, so the board has its Done tasks.
async fn board_select(handle: WindowHandle<Root>, cx: &mut AsyncApp) -> Result<()> {
    let board = handle.update(cx, |root, _, cx| root.task_view().read(cx).board().clone())?;
    in_window(handle, cx, |window, cx| {
        window.focus(&board.focus_handle(cx), cx)
    })?;
    sleep(SETTLE, cx).await;
    let down = Keystroke::parse("down").map_err(|error| anyhow!("{error}"))?;
    for _ in 0..RUNS {
        let before = selected(handle, cx)?;
        in_window(handle, cx, |window, cx| {
            window.dispatch_keystroke(down.clone(), cx)
        })?;
        let (start, drawn) = drawn_when(handle, cx, |_, _| true).await?;
        let after = selected(handle, cx)?;
        if after == before {
            return Err(anyhow!("the Down key did not move the board's selection"));
        }
        let took = drawn.saturating_duration_since(start);
        record("board_select_frame", took, cx);
        sleep(SETTLE, cx).await;
    }
    Ok(())
}

fn selected(handle: WindowHandle<Root>, cx: &mut AsyncApp) -> Result<Option<String>> {
    handle.update(cx, |root, _, cx| root.dashboard().read(cx).selected.clone())
}

fn open(handle: WindowHandle<Root>, id: &str, cx: &mut AsyncApp) -> Result<()> {
    handle.update(cx, |root, _, cx| {
        root.dashboard()
            .update(cx, |dashboard, cx| dashboard.open(id, cx));
    })
}

fn back(handle: WindowHandle<Root>, cx: &mut AsyncApp) -> Result<()> {
    handle.update(cx, |root, _, cx| {
        root.dashboard()
            .update(cx, |dashboard, cx| dashboard.back(cx));
    })
}
