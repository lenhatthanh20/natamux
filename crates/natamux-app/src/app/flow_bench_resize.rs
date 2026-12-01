//! The resize flow: the window steps between two sizes with 6 panes in the Agents grid, and the
//! frame times come from the perf overlay's frame clock. It runs on empty screens (the control,
//! `resize_*`) and on panes that each hold a full history (`resize_full_*`).

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use gpui::{App, AsyncApp, WindowHandle, px, size};
use natamux_proto::terminals::history::scrollback_lines;

use super::super::{in_window, sleep};
use super::{PANES, PANES_OPEN, back, overlay_on};
use crate::app::fake_daemon;
use crate::app::window::Root;
use crate::perf::{overlay, stats};
use crate::terminals::agent_panes::pane_candidates;
use crate::terminals::terminal_cache::{TerminalCache, terminal_key};

/// The window steps between two sizes this many times, this often.
const RESIZES: usize = 40;
const RESIZE_EVERY: Duration = Duration::from_millis(50);
const SIZES: [(f32, f32); 2] = [(1280., 800.), (1100., 700.)];
/// As the memory flow: history lines this wide, as many as a terminal of this width keeps.
const HISTORY_COLS: u16 = 120;
/// The panes parse a full history within this.
const HISTORY_PARSED: Duration = Duration::from_secs(4);

/// Window resize with 6 panes in the Agents grid and empty screens. The steps run `repeat`
/// times.
pub(super) async fn resize(
    handle: WindowHandle<Root>,
    repeat: usize,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    let ids: Vec<String> = fake_daemon::shared()
        .tasks_with_terminals()
        .into_iter()
        .take(PANES)
        .collect();
    steps(handle, repeat, ids, "resize", extra, cx).await
}

/// The same with a full history in each of the 6 panes, as the memory flow fills them. The panes
/// are terminals never open before, so their first read has the history.
pub(super) async fn resize_full(
    handle: WindowHandle<Root>,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    let ids = handle.update(cx, |root, _, cx| {
        let app: &App = cx;
        let tasks = &root.dashboard().read(app).data.tasks;
        let all: Vec<String> = pane_candidates(tasks, &[])
            .into_iter()
            .map(|task| task.id.clone())
            .collect();
        let fresh = all
            .into_iter()
            .filter(|id| TerminalCache::cached(&terminal_key(id, "1"), app).is_none());
        fresh.take(PANES).collect::<Vec<String>>()
    })?;
    if ids.len() < PANES {
        return Err(anyhow!("only {} pane terminals were never open", ids.len()));
    }
    let width = usize::from(HISTORY_COLS);
    let line = format!("{:<width$}\r\n", "history line of the resize flow");
    let screen = line.repeat(scrollback_lines(HISTORY_COLS));
    let fake = fake_daemon::shared();
    for id in &ids {
        fake.set_screen(id, "1", screen.clone());
    }
    drop(screen);
    steps(handle, 1, ids, "resize_full", extra, cx).await
}

/// The window steps with `ids` in the grid; the numbers go to `extra` as `<prefix>_frame_*`.
async fn steps(
    handle: WindowHandle<Root>,
    repeat: usize,
    ids: Vec<String>,
    prefix: &str,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    extra.insert(format!("{prefix}_panes"), ids.len() as f64);
    let full = prefix != "resize";
    handle.update(cx, |root, _, cx| {
        root.dashboard().update(cx, |dashboard, cx| {
            dashboard.set_agent_panes(Some(ids), cx);
            dashboard.open_agents(cx);
        });
    })?;
    sleep(if full { HISTORY_PARSED } else { PANES_OPEN }, cx).await;
    overlay_on(true, handle, cx)?;
    for step in 0..RESIZES * repeat {
        let (width, height) = SIZES[step % SIZES.len()];
        in_window(handle, cx, |window, _| {
            window.resize(size(px(width), px(height)))
        })?;
        sleep(RESIZE_EVERY, cx).await;
    }
    let (summary, mut times) = cx.update(|cx| {
        let stats = &cx.global::<overlay::Perf>().stats;
        let times: Vec<Duration> = stats.frame_samples().map(|(took, _)| took).collect();
        (stats.summary(Instant::now(), true), times)
    });
    times.sort();
    overlay_on(false, handle, cx)?;
    let (width, height) = SIZES[0];
    in_window(handle, cx, |window, _| {
        window.resize(size(px(width), px(height)))
    })?;
    if summary.frames == 0 {
        return Err(anyhow!("no frame was drawn while the window resized"));
    }
    let ms = |duration: Duration| duration.as_secs_f64() * 1000.0;
    extra.insert(format!("{prefix}_frame_p50_ms"), ms(summary.p50));
    extra.insert(format!("{prefix}_frame_p99_ms"), ms(summary.p99));
    let slow = summary.over_one_refresh as f64;
    extra.insert(format!("{prefix}_frames_over_1_refresh"), slow);
    extra.insert(format!("{prefix}_frames"), summary.frames as f64);
    let p95 = stats::percentile(&times, 0.95);
    extra.insert(format!("{prefix}_frame_p95_ms"), ms(p95));
    let max = times.last().copied().unwrap_or_default();
    extra.insert(format!("{prefix}_frame_max_ms"), ms(max));
    back(handle, cx)
}
