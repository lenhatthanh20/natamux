//! The terminal flows, each on the Agents grid with 6 panes.
//!
//! Flood: one pane prints lines from the fake. Draws per wake: the window's draws while it
//! prints, less those of the quiet grid before, over the output events. Then the frame times
//! while it prints, from the perf overlay's frame clock.
//!
//! Key to glyph: letters typed into a pane whose fake terminal echoes them, timed as gate 2 does
//! (`perf/stats.rs`), once in a quiet grid and once while another pane prints.
//!
//! Memory: the app's RSS before 6 panes with a full history open, once they show it, and once
//! they are hidden, per terminal.
//!
//! The flows of the owner's scale (full-screen panes, wide pane, wheel, drag, find, grid events,
//! parse speed) are in `flow_bench_tui.rs`.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use gpui::{App, AsyncApp, Entity, Focusable as _, Keystroke, WindowHandle};
use natamux_client::TerminalStatus;
use natamux_proto::terminals::history::scrollback_lines;

use super::super::{SETTLE, any_frame, drawn_when, in_window, record, sleep};
use super::{PANES, PANES_OPEN, QUIET_FOR, back, overlay_on};
use crate::app::fake_daemon;
use crate::app::window::Root;
use crate::components::motion;
use crate::perf::report::process_usage;
use crate::perf::{draws, overlay, stats};
use crate::terminals::agent_panes::pane_candidates;
use crate::terminals::remote_terminal::RemoteTerminal;
use crate::terminals::terminal_cache::{TerminalCache, terminal_key};

/// An agent that prints fast, as a build log does.
const LINES_PER_SECOND: u32 = 100;
const FLOOD_FOR: Duration = Duration::from_secs(4);
/// Flows of the frame's own work, frame start to end of draw: `<flow>_p50_ms`, `<flow>_p95_ms`.
const FLOOD_DRAW: &str = "term_flood_draw";
const GRID_DRAW: &str = "term_grid_draw";
/// Lines a second of each pane in the grid flow: a pane of a busy agent.
const GRID_LINES_PER_SECOND: u32 = 10;
/// Letters typed into the echoing pane, as gate 2 types: a fast typist.
const KEYS: usize = 60;
const KEY_GAP: Duration = Duration::from_millis(150);
const LETTERS: &[u8] = b"abcdefghijklmnopqrstuvwxyz";
/// The memory flow's history lines are this wide, and there are as many as a terminal of this
/// width keeps.
const HISTORY_COLS: u16 = 120;
/// The panes parse a full history within this.
const HISTORY_PARSED: Duration = Duration::from_secs(4);
/// Focus changes timed, after one warm-up.
const FOCUS_RUNS: usize = 10;
/// The strip waits 200 ms before it shows; draws are counted from after that, for a second.
const STRIP_SHOWN: Duration = Duration::from_millis(500);
const LINK_DOWN_FOR: Duration = Duration::from_secs(1);

#[path = "flow_bench_tui.rs"]
mod tui;
pub(super) use tui::{drag, find_stall, grid_events, parse_app, scroll, tui_spinner, wide};

pub(super) async fn flood(
    handle: WindowHandle<Root>,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    back(handle, cx)?;
    let (ids, fresh) = handle.update(cx, |root, _, cx| {
        let app: &App = cx;
        let tasks = &root.dashboard().read(app).data.tasks;
        let ids: Vec<String> = pane_candidates(tasks, &[])
            .into_iter()
            .map(|task| task.id.clone())
            .collect();
        // A terminal open before keeps its ended feed: the flood needs one the grid opens now.
        let fresh = ids
            .iter()
            .find(|id| TerminalCache::cached(&terminal_key(id, "1"), app).is_none())
            .cloned();
        (ids, fresh)
    })?;
    let fresh = fresh.ok_or_else(|| anyhow!("every pane's terminal was open before"))?;
    let mut panes: Vec<String> = ids
        .into_iter()
        .filter(|id| *id != fresh)
        .take(PANES - 1)
        .collect();
    panes.push(fresh.clone());
    let flood = fake_daemon::shared().flood(&fresh, "1", LINES_PER_SECOND);
    handle.update(cx, |root, _, cx| {
        root.dashboard().update(cx, |dashboard, cx| {
            dashboard.set_agent_panes(Some(panes), cx);
            dashboard.open_agents(cx);
        });
    })?;
    sleep(PANES_OPEN, cx).await;
    draws::take();
    sleep(QUIET_FOR, cx).await;
    let quiet = draws::take() as f64 / QUIET_FOR.as_secs_f64();
    flood.set_printing(true);
    sleep(FLOOD_FOR, cx).await;
    let drawn = draws::take() as f64 - quiet * FLOOD_FOR.as_secs_f64();
    let wakes = flood.sent();
    if wakes == 0 {
        return Err(anyhow!("the pane of {fresh} never opened its terminal"));
    }
    extra.insert("term_draws_per_wake".into(), drawn.max(0.) / wakes as f64);
    overlay_on(true, handle, cx)?;
    let sampled = draw_times(handle, FLOOD_DRAW, FLOOD_FOR, cx).await;
    let mut times: Vec<Duration> = cx.update(|cx| {
        let stats = &cx.global::<overlay::Perf>().stats;
        stats.frame_samples().map(|(took, _)| took).collect()
    });
    overlay_on(false, handle, cx)?;
    drop(flood);
    sampled?;
    times.sort();
    if times.is_empty() {
        return Err(anyhow!("no frame was drawn while the pane printed"));
    }
    let p95 = stats::percentile(&times, 0.95);
    extra.insert("term_flood_frame_p95_ms".into(), p95.as_secs_f64() * 1000.0);
    back(handle, cx)
}

/// Every frame drawn in the next `span` is one run of `flow`: its start to the end of its draw,
/// not the gap between frames.
async fn draw_times(
    handle: WindowHandle<Root>,
    flow: &str,
    span: Duration,
    cx: &mut AsyncApp,
) -> Result<()> {
    let until = Instant::now() + span;
    while Instant::now() < until {
        let (start, drawn) = drawn_when(handle, cx, any_frame(0)).await?;
        record(flow, drawn.saturating_duration_since(start), cx);
    }
    Ok(())
}

/// The Agents grid with all 6 panes printing `GRID_LINES_PER_SECOND` lines a second; the frames
/// drawn meanwhile are the runs of `term_grid_draw`.
pub(super) async fn grid(handle: WindowHandle<Root>, cx: &mut AsyncApp) -> Result<()> {
    back(handle, cx)?;
    let (ids, fresh) = candidates(handle, PANES, cx)?;
    let fake = fake_daemon::shared();
    let floods: Vec<_> = fresh
        .iter()
        .map(|id| fake.flood(id, "1", GRID_LINES_PER_SECOND))
        .collect();
    open_grid(handle, &ids, &fresh, cx)?;
    sleep(PANES_OPEN, cx).await;
    for flood in &floods {
        flood.set_printing(true);
    }
    let sampled = draw_times(handle, GRID_DRAW, FLOOD_FOR, cx).await;
    drop(floods);
    sampled?;
    back(handle, cx)
}

/// Key to glyph and key to echo p95 of `KEYS` letters typed into a pane whose fake terminal
/// echoes them, as `<name>_to_glyph_p95_ms` and `<name>_to_echo_p95_ms`; with `flooding`,
/// another pane prints as in the flood flow.
pub(super) async fn key(
    handle: WindowHandle<Root>,
    name: &str,
    flooding: bool,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    back(handle, cx)?;
    let (ids, fresh) = candidates(handle, 1 + usize::from(flooding), cx)?;
    let fake = fake_daemon::shared();
    let typed = fresh[0].clone();
    let echo = fake.echo(&typed, "1");
    let mut flood = None;
    if let Some(id) = fresh.get(1) {
        flood = Some(fake.flood(id, "1", LINES_PER_SECOND));
    }
    open_grid(handle, &ids, &fresh, cx)?;
    sleep(PANES_OPEN, cx).await;
    let terminal = opened(&typed, cx)?;
    in_window(handle, cx, |window, cx| {
        let focus = terminal.read(cx).view.focus_handle(cx);
        window.focus(&focus, cx);
    })?;
    if let Some(flood) = &flood {
        flood.set_printing(true);
    }
    overlay_on(true, handle, cx)?;
    sleep(SETTLE, cx).await;
    for index in 0..KEYS {
        let letter = char::from(LETTERS[index % LETTERS.len()]).to_string();
        let keystroke = Keystroke::parse(&letter).map_err(|error| anyhow!("{error}"))?;
        in_window(handle, cx, |window, cx| {
            window.dispatch_keystroke(keystroke, cx);
        })?;
        sleep(KEY_GAP, cx).await;
    }
    let summary = cx.update(|cx| {
        let stats = &cx.global::<overlay::Perf>().stats;
        stats.summary(Instant::now(), true)
    });
    overlay_on(false, handle, cx)?;
    drop((echo, flood));
    let (Some(glyph), Some(echoed)) = (summary.key_to_glyph_p95, summary.key_to_echo_p95) else {
        return Err(anyhow!("no key came back from the pane of {typed}"));
    };
    extra.insert(format!("{name}_to_glyph_p95_ms"), ms(glyph));
    extra.insert(format!("{name}_to_echo_p95_ms"), ms(echoed));
    back(handle, cx)
}

/// The app's RSS growth per terminal, in MB, for 6 panes whose screens come with a full
/// `history`, or empty: once the panes show them (`app_rss_per_terminal_mb`,
/// `app_rss_per_empty_terminal_mb`) and once the terminals are hidden
/// (`app_rss_per_hidden_terminal_mb`, `app_rss_per_hidden_empty_terminal_mb`). The screens are
/// in the fake before the first read, so only the terminals count.
pub(super) async fn memory(
    handle: WindowHandle<Root>,
    history: bool,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    back(handle, cx)?;
    let (ids, fresh) = candidates(handle, PANES, cx)?;
    let width = usize::from(HISTORY_COLS);
    let line = format!("{:<width$}\r\n", "history line of the memory flow");
    let rows = if history {
        scrollback_lines(HISTORY_COLS)
    } else {
        0
    };
    let screen = line.repeat(rows);
    let fake = fake_daemon::shared();
    for id in &fresh {
        fake.set_screen(id, "1", screen.clone());
    }
    drop(screen);
    let before = rss_mb()?;
    open_grid(handle, &ids, &fresh, cx)?;
    sleep(HISTORY_PARSED, cx).await;
    let open = rss_mb()?;
    let mut terminals = Vec::new();
    for id in &fresh {
        terminals.push(opened(id, cx)?);
    }
    back(handle, cx)?;
    cx.update(|cx| {
        for terminal in &terminals {
            terminal.update(cx, |terminal, cx| terminal.set_visible(false, cx));
        }
    });
    sleep(Duration::from_secs(1), cx).await;
    let hidden = rss_mb()?;
    let per_terminal = |mb: f64| (mb - before) / terminals.len() as f64;
    let kind = if history { "" } else { "empty_" };
    let (shown, parked) = (per_terminal(open), per_terminal(hidden));
    extra.insert(format!("app_rss_per_{kind}terminal_mb"), shown);
    extra.insert(format!("app_rss_per_hidden_{kind}terminal_mb"), parked);
    Ok(())
}

/// The ids of the pane candidates, and the first `count` of them whose Terminal 1 was never
/// opened: a terminal opened before keeps its ended feed, and a flow needs one that opens now.
fn candidates(
    handle: WindowHandle<Root>,
    count: usize,
    cx: &mut AsyncApp,
) -> Result<(Vec<String>, Vec<String>)> {
    let (ids, fresh) = handle.update(cx, |root, _, cx| {
        let app: &App = cx;
        let tasks = &root.dashboard().read(app).data.tasks;
        let ids: Vec<String> = pane_candidates(tasks, &[])
            .into_iter()
            .map(|task| task.id.clone())
            .collect();
        let fresh: Vec<String> = ids
            .iter()
            .filter(|id| TerminalCache::cached(&terminal_key(id, "1"), app).is_none())
            .take(count)
            .cloned()
            .collect();
        (ids, fresh)
    })?;
    if fresh.len() < count {
        return Err(anyhow!(
            "only {} pane terminals were never open",
            fresh.len()
        ));
    }
    Ok((ids, fresh))
}

/// The Agents grid with `fresh` first, filled up to `PANES` from `ids`.
fn open_grid(
    handle: WindowHandle<Root>,
    ids: &[String],
    fresh: &[String],
    cx: &mut AsyncApp,
) -> Result<()> {
    let mut panes = fresh.to_vec();
    let others = ids.iter().filter(|id| !fresh.contains(id));
    panes.extend(others.take(PANES.saturating_sub(fresh.len())).cloned());
    handle.update(cx, |root, _, cx| {
        root.dashboard().update(cx, |dashboard, cx| {
            dashboard.set_agent_panes(Some(panes), cx);
            dashboard.open_agents(cx);
        });
    })
}

/// The terminal a pane of the grid opened for `id`.
fn opened(id: &str, cx: &mut AsyncApp) -> Result<Entity<RemoteTerminal>> {
    let key = terminal_key(id, "1");
    cx.update(|cx| TerminalCache::cached(&key, cx))
        .ok_or_else(|| anyhow!("the pane of {id} never opened its terminal"))
}

fn rss_mb() -> Result<f64> {
    let usage = process_usage().ok_or_else(|| anyhow!("no memory number from ps"))?;
    Ok(usage.rss_bytes as f64 / 1024.0 / 1024.0)
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

/// `focus_gain_draw_ms`: the frame after the window becomes active again, on the Agents grid with
/// 6 panes. It drives what the app does on a focus change (`motion::set_active`, which
/// `window_watch.rs` calls), so the real OS focus never moves.
pub(super) async fn focus_gain(
    handle: WindowHandle<Root>,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    back(handle, cx)?;
    let (ids, fresh) = candidates(handle, PANES, cx)?;
    open_grid(handle, &ids, &fresh, cx)?;
    sleep(PANES_OPEN, cx).await;
    let was_active = cx.update(|cx| motion::window_active(cx));
    let runs = focus_runs(handle, cx).await;
    cx.update(|cx| motion::set_active(was_active, cx));
    let mut runs = runs?;
    extra.insert("focus_gain_draw_ms".into(), ms(median(&mut runs)));
    back(handle, cx)
}

async fn focus_runs(handle: WindowHandle<Root>, cx: &mut AsyncApp) -> Result<Vec<Duration>> {
    let mut runs = Vec::new();
    for run in 0..=FOCUS_RUNS {
        cx.update(|cx| motion::set_active(false, cx));
        sleep(SETTLE, cx).await;
        cx.update(|cx| motion::set_active(true, cx));
        let (start, drawn) = drawn_when(handle, cx, any_frame(0)).await?;
        if run > 0 {
            runs.push(drawn.saturating_duration_since(start));
        }
        sleep(SETTLE, cx).await;
    }
    Ok(runs)
}

fn median(runs: &mut [Duration]) -> Duration {
    runs.sort();
    runs.get(runs.len() / 2).copied().unwrap_or_default()
}

/// `reconnect_grid_6_draws`: the window's draws in one second while the 6 panes of the Agents
/// grid show the strip after a link drop. The fake sends `Reconnecting`, then `Open` again.
pub(super) async fn reconnect_grid(
    handle: WindowHandle<Root>,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    back(handle, cx)?;
    let (ids, fresh) = candidates(handle, PANES, cx)?;
    let fake = fake_daemon::shared();
    let echoes: Vec<_> = fresh.iter().map(|id| fake.echo(id, "1")).collect();
    open_grid(handle, &ids, &fresh, cx)?;
    sleep(PANES_OPEN, cx).await;
    let terminals = fresh
        .iter()
        .map(|id| opened(id, cx))
        .collect::<Result<Vec<_>>>()?;
    for echo in &echoes {
        echo.send_status(&TerminalStatus::Reconnecting);
    }
    sleep(STRIP_SHOWN, cx).await;
    let down = cx.update(|cx| {
        let app: &App = cx;
        let strip = TerminalStatus::Reconnecting;
        terminals
            .iter()
            .all(|terminal| *terminal.read(app).status() == strip)
    });
    draws::take();
    sleep(LINK_DOWN_FOR, cx).await;
    let drawn = draws::take();
    for echo in &echoes {
        echo.send_status(&TerminalStatus::Open);
    }
    sleep(SETTLE, cx).await;
    if !down {
        return Err(anyhow!("a pane did not show Reconnecting after the drop"));
    }
    extra.insert("reconnect_grid_6_draws".into(), drawn as f64);
    back(handle, cx)
}
