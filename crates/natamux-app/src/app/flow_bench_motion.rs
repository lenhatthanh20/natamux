//! The input and motion flows of the owner's scale (T-0438, A7): a click on a sidebar row, a wheel
//! turn over the sidebar, the pointer over a big diff, the frames of a window at rest with many
//! running tasks, and the blur of 600 tasks. They send real platform input (`click`, `hover`).
//! Each row is a frame: its start to the end of its draw. The first run of each is dropped.

use std::collections::BTreeMap;
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow};
use gpui::{
    AsyncApp, Keystroke, Modifiers, PlatformInput, ScrollDelta, ScrollWheelEvent, TouchPhase,
    WindowHandle, point, px,
};
use ui::ContextMenu;

use super::super::big::paced::median_ms;
use super::super::{MANY_RUNS, SETTLE, any_frame, drawn_when, in_window, record, sleep};
use super::back;
use super::input::{click, hover};
use crate::app::fake_daemon;
use crate::app::window::Root;
use crate::components::menu::MenuLayer;

/// Tasks and projects of the sidebar flows: 50 projects of 30 tasks.
pub(super) const TASKS: usize = 1_500;
pub(super) const PROJECTS: usize = 50;
/// Tasks the blur flow hides: 20 projects of 30.
const BLURRED_PROJECTS: usize = 20;
/// Where a task row of the sidebar can be: the sidebar's middle, and the y values tried.
const SIDEBAR_X: f32 = 170.;
const ROW_Y_FROM: f32 = 90.;
const ROW_Y_TO: f32 = 420.;
const ROW_Y_STEP: f32 = 22.;
/// Wheel steps one way before the sidebar turns back.
const SCROLL_TURN: usize = 15;
/// Frames of a window at rest, and the wait between them: the clock of the motion is 125 ms.
const IDLE_FRAMES: usize = 40;
const IDLE_GAP: Duration = Duration::from_millis(140);
const DIFF_FILE: &str = "bench/big_diff.ts";
/// Pointer stops over the diff, top to bottom.
const HOVER_STOPS: usize = 24;
/// Rows of the menu the app opens for a long list, and where its corner is.
const MENU_ROWS: usize = 200;
const MENU_AT: f32 = 120.;
const MENU_RUNS: usize = 10;

/// The fake grows to `TASKS` tasks in `projects` projects (`PROJECTS`, or `--bench-projects`).
pub(super) async fn prepare(
    handle: WindowHandle<Root>,
    projects: usize,
    cx: &mut AsyncApp,
) -> Result<()> {
    let fake = fake_daemon::shared();
    fake.grow_tasks(TASKS, 0);
    fake.grow_projects(projects);
    back(handle, cx)?;
    sleep(Duration::from_secs(1), cx).await;
    Ok(())
}

/// The draw of the frame after the last action, recorded under `flow` unless it is the warm-up.
async fn draw_of(
    handle: WindowHandle<Root>,
    flow: &str,
    keep: bool,
    cx: &mut AsyncApp,
) -> Result<()> {
    let (start, drawn) = drawn_when(handle, cx, any_frame(0)).await?;
    if keep {
        record(flow, drawn.saturating_duration_since(start), cx);
    }
    Ok(())
}

fn open_task(handle: WindowHandle<Root>, cx: &mut AsyncApp) -> Result<Option<String>> {
    handle.update(cx, |root, _, cx| {
        root.dashboard().read(cx).open_task.clone()
    })
}

/// The y of a sidebar row that opens a task when it is clicked: which row is a task depends on
/// the folds, so the first y that opens one is kept.
async fn find_row(handle: WindowHandle<Root>, cx: &mut AsyncApp) -> Result<f32> {
    let mut y = ROW_Y_FROM;
    while y <= ROW_Y_TO {
        click(handle, point(px(SIDEBAR_X), px(y)), cx)?;
        sleep(SETTLE, cx).await;
        if open_task(handle, cx)?.is_some() {
            return Ok(y);
        }
        y += ROW_Y_STEP;
    }
    Err(anyhow!("no click on the sidebar opened a task"))
}

/// `click_task_row_1500_draw`: the frame after a click on a task row of the sidebar.
pub(super) async fn click_task_row(handle: WindowHandle<Root>, cx: &mut AsyncApp) -> Result<()> {
    back(handle, cx)?;
    sleep(SETTLE, cx).await;
    let y = find_row(handle, cx).await?;
    for run in 0..=MANY_RUNS {
        back(handle, cx)?;
        sleep(SETTLE, cx).await;
        click(handle, point(px(SIDEBAR_X), px(y)), cx)?;
        draw_of(handle, "click_task_row_1500_draw", run > 0, cx).await?;
    }
    back(handle, cx)
}

/// `scroll_sidebar_1500_frame`: the frame after one wheel step over the sidebar, down for
/// `SCROLL_TURN` steps, then up.
pub(super) async fn scroll_sidebar(handle: WindowHandle<Root>, cx: &mut AsyncApp) -> Result<()> {
    back(handle, cx)?;
    sleep(SETTLE, cx).await;
    for run in 0..=MANY_RUNS {
        let lines = if (run / SCROLL_TURN).is_multiple_of(2) {
            -3.
        } else {
            3.
        };
        in_window(handle, cx, |window, cx| {
            let middle = window.viewport_size().height / 2.;
            window.dispatch_event(
                PlatformInput::ScrollWheel(ScrollWheelEvent {
                    position: point(px(SIDEBAR_X), middle),
                    delta: ScrollDelta::Lines(point(0., lines)),
                    modifiers: Modifiers::default(),
                    touch_phase: TouchPhase::Moved,
                }),
                cx,
            );
        })?;
        draw_of(handle, "scroll_sidebar_1500_frame", run > 0, cx).await?;
    }
    Ok(())
}

/// `hover_diff_hunk_draw`: the frame after the pointer moved over the big diff, one stop at a
/// time from top to bottom. Needs the diff that `diff_open` adds to the fake.
pub(super) async fn hover_diff_hunk(handle: WindowHandle<Root>, cx: &mut AsyncApp) -> Result<()> {
    let fake = fake_daemon::shared();
    let ids = handle.update(cx, |root, _, cx| {
        let tasks = &root.dashboard().read(cx).data.tasks;
        tasks.iter().map(|task| task.id.clone()).collect::<Vec<_>>()
    })?;
    let id = ids
        .into_iter()
        .find(|id| fake.file_diff(id, DIFF_FILE).is_ok())
        .ok_or_else(|| anyhow!("the big diff is not in the fake"))?;
    handle.update(cx, |root, _, cx| {
        root.dashboard()
            .update(cx, |dashboard, cx| dashboard.open_changes(&id, false, cx));
    })?;
    sleep(Duration::from_secs(1), cx).await;
    let changes = handle.update(cx, |root, _, cx| {
        root.workspace_view().read(cx).changes_view().clone()
    })?;
    handle.update(cx, |_, _, cx| {
        changes.update(cx, |changes, cx| changes.shot_pick(DIFF_FILE, cx))
    })?;
    let view = changes.clone();
    let shown = drawn_when(handle, cx, move |_, cx| {
        view.read(cx).shot_shown(DIFF_FILE, cx)
    });
    shown.await.context("the big diff was not shown")?;
    sleep(SETTLE, cx).await;
    let size = in_window(handle, cx, |window, _| window.viewport_size())?;
    let x = size.width * 0.6;
    let (top, span) = (size.height * 0.2, size.height * 0.6);
    for stop in 0..=HOVER_STOPS {
        let down = stop as f32 / HOVER_STOPS as f32;
        hover(handle, point(x, top + span * down), cx)?;
        draw_of(handle, "hover_diff_hunk_draw", stop > 0, cx).await?;
    }
    back(handle, cx)
}

/// Frames of a window at rest: `flow` gets the draw of each frame the motion clock brings. No
/// frame within the wait is an error, so a row is never made of a window that did not move.
pub(super) async fn idle_frames(
    handle: WindowHandle<Root>,
    flow: &str,
    cx: &mut AsyncApp,
) -> Result<()> {
    for frame in 0..=IDLE_FRAMES {
        sleep(IDLE_GAP, cx).await;
        draw_of(handle, flow, frame > 0, cx).await?;
    }
    Ok(())
}

/// `anim_running_30_draw`: the frames of the sidebar while running tasks pulse. The fake's tasks
/// have at least 30 running ones.
pub(super) async fn anim_running(handle: WindowHandle<Root>, cx: &mut AsyncApp) -> Result<()> {
    back(handle, cx)?;
    sleep(SETTLE, cx).await;
    idle_frames(handle, "anim_running_30_draw", cx).await
}

/// `blur_sidebar_600_frame`: the frame after the names of 600 tasks (20 projects) are blurred,
/// and the frame after they are clear again.
pub(super) async fn blur_sidebar(handle: WindowHandle<Root>, cx: &mut AsyncApp) -> Result<()> {
    back(handle, cx)?;
    let repos = handle.update(cx, |root, _, cx| {
        let repos = &root.dashboard().read(cx).data.repos;
        let from = repos.len().saturating_sub(BLURRED_PROJECTS);
        let last = repos.iter().skip(from);
        last.map(|repo| repo.id.clone()).collect::<Vec<_>>()
    })?;
    for run in 0..=MANY_RUNS / 3 {
        for _ in 0..2 {
            let repos = repos.clone();
            handle.update(cx, |root, _, cx| {
                root.dashboard().update(cx, |dashboard, cx| {
                    for repo in &repos {
                        dashboard.toggle_blurred(repo, cx);
                    }
                });
            })?;
            draw_of(handle, "blur_sidebar_600_frame", run > 0, cx).await?;
            sleep(SETTLE, cx).await;
        }
    }
    Ok(())
}

/// `menu_open_200_draw_ms`: the frame that first draws a context menu of `MENU_ROWS` rows, opened
/// as the app opens one (`MenuLayer::open`). Escape closes it between runs.
pub(super) async fn menu_open(
    handle: WindowHandle<Root>,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    back(handle, cx)?;
    sleep(SETTLE, cx).await;
    let mut runs = Vec::new();
    for run in 0..=MENU_RUNS {
        in_window(handle, cx, |window, cx| {
            let menu = ContextMenu::build(window, cx, |mut menu, _, _| {
                for row in 0..MENU_ROWS {
                    menu = menu.entry(format!("Menu row {row}"), None, |_, _| {});
                }
                menu
            });
            MenuLayer::open(menu, point(px(MENU_AT), px(MENU_AT)), window, cx);
        })?;
        let (start, drawn) = drawn_when(handle, cx, any_frame(0)).await?;
        if run > 0 {
            runs.push(drawn.saturating_duration_since(start));
        }
        let escape = Keystroke::parse("escape").map_err(|error| anyhow!("{error}"))?;
        in_window(handle, cx, |window, cx| {
            window.dispatch_keystroke(escape, cx)
        })?;
        sleep(SETTLE, cx).await;
        if cx.update(|cx| MenuLayer::is_open(cx)) {
            return Err(anyhow!("Escape did not close the menu"));
        }
    }
    extra.insert("menu_open_200_draw_ms".into(), median_ms(runs));
    Ok(())
}
