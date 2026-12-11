//! The terminal flows of the owner's scale (T-0438, A2). Output comes from the fake's echo: the
//! flow types text into the pane, and the fake sends it back as output, through the same feed as a
//! real shell's. Input is sent through the window's own dispatch (`shots_input`).
//!
//! `term_tui_spinner_draw_*`: 6 full-screen panes, one status row changes 20 times a second.
//! `term_wide_draw_*`: one pane of about 240 x 70 cells, the same status row. `term_scroll_draw_*`:
//! the wheel over 6 panes that hold a full history. `term_select_draw_*`: a mouse drag over one
//! pane. `term_find_stall_max_ms`: the longest gap between two frames while a find scans the
//! history. `agents_grid_*`: events of tasks the grid does not show. `term_parse_app_mb_s`: output
//! to the pane, to the last byte parsed. The frame rows are frame start to the end of its draw.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::pin::pin;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use futures::future::{Either, select};
use gpui::{
    AsyncApp, Bounds, Entity, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, PlatformInput, WindowHandle, point, px, size,
};

use super::super::{PANES, PANES_OPEN, QUIET_FOR, back};
use super::{HISTORY_COLS, HISTORY_PARSED, candidates, open_grid, opened};
use crate::app::fake_daemon;
use crate::app::flow_bench::big::paced::{center_of, frame_within, median_ms, paced, viewport};
use crate::app::flow_bench::{SETTLE, any_frame, drawn_when, in_window, sleep};
use crate::app::shots_input::{send, wheel};
use crate::app::window::Root;
use crate::perf::draws;
use crate::terminals::remote_terminal::RemoteTerminal;
use natamux_proto::terminals::history::scrollback_lines;

const SPIN_FOR: Duration = Duration::from_secs(5);
/// 20 changes of the status row a second.
const SPIN_GAP: Duration = Duration::from_millis(50);
const TUI_DRAW: &str = "term_tui_spinner_draw";
const WIDE_DRAW: &str = "term_wide_draw";
const SCROLL_DRAW: &str = "term_scroll_draw";
const SELECT_DRAW: &str = "term_select_draw";
/// The rows and columns the full-screen picture draws; a smaller pane shows part of it.
const TUI_ROWS: usize = 80;
const TUI_COLS: usize = 250;
const WIDE_COLS: f32 = 240.;
const WIDE_ROWS: f32 = 70.;
/// A new size reaches the shell, and the screen is laid out again, within this.
const SIZE_SETTLED: Duration = Duration::from_millis(1500);
const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
const DRAG_FOR: Duration = Duration::from_secs(4);
const DRAG_GAP: Duration = Duration::from_millis(16);
/// A wheel turn of this many lines, 60 times a second, up for 40 turns and then down.
const WHEEL_LINES: f32 = 3.;
const WHEEL_TURNS: usize = 40;
const FIND_TERM: &str = "match";
const FIND_LINE: &str = "match match match match match match";
/// The window is looked at this long after the matches show.
const FIND_AFTER: Duration = Duration::from_millis(500);
const GRID_TASKS: usize = 1_000;
/// Tasks the grid does not show, and the events sent to them.
const GRID_OTHERS: usize = 50;
const GRID_EVENTS: usize = 100;
const GRID_EVENT_GAP: Duration = Duration::from_millis(50);
const GRID_TIMED: usize = 30;
const PARSE_BYTES: usize = 8 * 1024 * 1024;
const PARSE_DONE: &str = "parse-done";
const PARSE_WITHIN: Duration = Duration::from_secs(60);

/// A full-screen program: the alternate screen, no wrapping, each row placed by a cursor move
/// and drawn in runs of colours.
fn tui_screen() -> String {
    let mut screen = String::from("\x1b[?1049h\x1b[?7l\x1b[2J");
    for row in 1..=TUI_ROWS {
        let _ = write!(screen, "\x1b[{row};1H");
        for part in 0..TUI_COLS / 10 {
            let colour = 31 + (row + part) % 6;
            let bold = if part.is_multiple_of(4) { "1;" } else { "" };
            let label = format!("r{row}c{part}");
            let _ = write!(screen, "\x1b[{bold}{colour}m{label:<10}");
        }
        screen.push_str("\x1b[0m");
    }
    screen
}

/// The first row, the status row: only this changes between two ticks.
fn status_row(tick: usize) -> String {
    let spinner = SPINNER[tick % SPINNER.len()];
    format!("\x1b[1;1H\x1b[7m {spinner} working {tick:>6} \x1b[0m")
}

/// The history a pane keeps, as the memory flow fills it, with `line` as each row.
fn history_screen(line: &str) -> String {
    let width = usize::from(HISTORY_COLS);
    let row = format!("{line:<width$}\r\n");
    row.repeat(scrollback_lines(HISTORY_COLS))
}

/// Cells across, cells down, and the cell size of the pane's screen.
fn grid_of(terminal: &Entity<RemoteTerminal>, cx: &mut AsyncApp) -> (usize, usize, (f32, f32)) {
    cx.update(|cx| {
        let content = terminal.read(cx).terminal().read(cx).last_content();
        let cell = content.terminal_bounds;
        let cell_size = (f32::from(cell.cell_width), f32::from(cell.cell_height));
        (content.columns, content.screen_lines, cell_size)
    })
}

/// The pixel area of the pane's grid, in window coordinates.
fn area_of(terminal: &Entity<RemoteTerminal>, cx: &mut AsyncApp) -> Bounds<Pixels> {
    cx.update(|cx| {
        let content = terminal.read(cx).terminal().read(cx).last_content();
        content.terminal_bounds.area
    })
}

fn open_one(handle: WindowHandle<Root>, id: &str, cx: &mut AsyncApp) -> Result<()> {
    let panes = vec![id.to_owned()];
    handle.update(cx, |root, _, cx| {
        root.dashboard().update(cx, |dashboard, cx| {
            dashboard.set_agent_panes(Some(panes), cx);
            dashboard.open_agents(cx);
        });
    })
}

/// `count` panes of full-screen programs, the status row of each changed 20 times a second. With
/// `wide` one pane, and the window is made as large as it takes for about 240 x 70 cells; the
/// size reached goes to `term_wide_cols` and `term_wide_rows`.
async fn spin(
    handle: WindowHandle<Root>,
    flow: &str,
    count: usize,
    wide: bool,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    back(handle, cx)?;
    let (ids, fresh) = candidates(handle, count, cx)?;
    let fake = fake_daemon::shared();
    let screen = tui_screen();
    let echoes: Vec<_> = fresh
        .iter()
        .map(|id| {
            fake.set_screen(id, "1", screen.clone());
            fake.echo(id, "1")
        })
        .collect();
    drop(screen);
    if wide {
        open_one(handle, &fresh[0], cx)?;
    } else {
        open_grid(handle, &ids, &fresh, cx)?;
    }
    sleep(PANES_OPEN, cx).await;
    let mut terminals = Vec::new();
    for id in &fresh {
        terminals.push(opened(id, cx)?);
    }
    let first_size = viewport(handle, cx)?;
    if wide {
        widen(handle, &terminals[0], first_size, extra, cx).await?;
    }
    let sent = paced(
        handle,
        flow,
        SPIN_FOR,
        SPIN_GAP,
        |tick, cx| {
            let text = status_row(tick);
            cx.update(|cx| {
                for terminal in &terminals {
                    terminal.update(cx, |terminal, _| terminal.type_text(&text));
                }
            });
            Ok(())
        },
        cx,
    )
    .await;
    drop(echoes);
    if wide {
        let (width, height) = first_size;
        in_window(handle, cx, |window, _| {
            window.resize(size(px(width), px(height)))
        })?;
    }
    sent?;
    back(handle, cx)
}

/// The window grows by the cells the pane lacks, so the pane has about `WIDE_COLS` x `WIDE_ROWS`.
async fn widen(
    handle: WindowHandle<Root>,
    terminal: &Entity<RemoteTerminal>,
    (width, height): (f32, f32),
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    let (cols, rows, (cell_width, cell_height)) = grid_of(terminal, cx);
    let new_width = width + (WIDE_COLS - cols as f32) * cell_width;
    let new_height = height + (WIDE_ROWS - rows as f32) * cell_height;
    in_window(handle, cx, |window, _| {
        window.resize(size(px(new_width), px(new_height)))
    })?;
    sleep(SIZE_SETTLED, cx).await;
    let (cols, rows, _) = grid_of(terminal, cx);
    extra.insert("term_wide_cols".into(), cols as f64);
    extra.insert("term_wide_rows".into(), rows as f64);
    Ok(())
}

/// 6 full-screen panes, one status row changing 20 times a second (`term_tui_spinner_draw_*`).
pub(crate) async fn tui_spinner(
    handle: WindowHandle<Root>,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    spin(handle, TUI_DRAW, PANES, false, extra, cx).await
}

/// One pane of about 240 x 70 cells (`term_wide_draw_*`).
pub(crate) async fn wide(
    handle: WindowHandle<Root>,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    spin(handle, WIDE_DRAW, 1, true, extra, cx).await
}

/// The wheel over 6 panes that hold a full history (`term_scroll_draw_*`).
pub(crate) async fn scroll(handle: WindowHandle<Root>, cx: &mut AsyncApp) -> Result<()> {
    back(handle, cx)?;
    let (ids, fresh) = candidates(handle, PANES, cx)?;
    let screen = history_screen("history line of the scroll flow");
    let fake = fake_daemon::shared();
    for id in &fresh {
        fake.set_screen(id, "1", screen.clone());
    }
    drop(screen);
    open_grid(handle, &ids, &fresh, cx)?;
    sleep(HISTORY_PARSED, cx).await;
    let mut centers = Vec::new();
    for id in &fresh {
        centers.push(center_of(area_of(&opened(id, cx)?, cx)));
    }
    let sent = paced(
        handle,
        SCROLL_DRAW,
        DRAG_FOR,
        DRAG_GAP,
        |tick, cx| {
            let up = (tick / WHEEL_TURNS).is_multiple_of(2);
            let lines = if up { WHEEL_LINES } else { -WHEEL_LINES };
            let events = centers.iter().flat_map(|at| wheel(*at, lines)).collect();
            send(handle, events, cx);
            Ok(())
        },
        cx,
    )
    .await;
    sent?;
    back(handle, cx)
}

/// A mouse drag over one pane with a full history (`term_select_draw_*`).
pub(crate) async fn drag(handle: WindowHandle<Root>, cx: &mut AsyncApp) -> Result<()> {
    back(handle, cx)?;
    let (ids, fresh) = candidates(handle, 1, cx)?;
    let screen = history_screen("history line of the select flow");
    fake_daemon::shared().set_screen(&fresh[0], "1", screen);
    open_grid(handle, &ids, &fresh, cx)?;
    sleep(HISTORY_PARSED, cx).await;
    let area = area_of(&opened(&fresh[0], cx)?, cx);
    let start = point(area.origin.x + px(8.), area.origin.y + px(8.));
    let (left, modifiers) = (MouseButton::Left, Modifiers::default());
    let down = PlatformInput::MouseDown(MouseDownEvent {
        button: left,
        position: start,
        modifiers,
        click_count: 1,
        first_mouse: false,
    });
    send(handle, vec![down], cx);
    let dragged = paced(
        handle,
        SELECT_DRAW,
        DRAG_FOR,
        DRAG_GAP,
        |tick, cx| {
            // Across the pane, then a row lower, so the selection grows over many lines.
            let across = (tick % 60) as f32 / 60.;
            let lower = ((tick / 60) % 8) as f32 / 8.;
            let position = point(
                area.origin.x + area.size.width * (0.1 + 0.8 * across),
                area.origin.y + area.size.height * (0.1 + 0.8 * lower),
            );
            let moved = PlatformInput::MouseMove(MouseMoveEvent {
                position,
                pressed_button: Some(left),
                modifiers,
            });
            send(handle, vec![moved], cx);
            Ok(())
        },
        cx,
    )
    .await;
    let up = PlatformInput::MouseUp(MouseUpEvent {
        button: left,
        position: start,
        modifiers,
        click_count: 1,
    });
    send(handle, vec![up], cx);
    dragged?;
    back(handle, cx)
}

/// A find with many matches in a full history, while the window draws. The longest gap between
/// the ends of two frames, from the start of the scan to `FIND_AFTER` after the matches show, is
/// `term_find_stall_max_ms`; the matches found are `term_find_matches`.
pub(crate) async fn find_stall(
    handle: WindowHandle<Root>,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    back(handle, cx)?;
    let (ids, fresh) = candidates(handle, 1, cx)?;
    fake_daemon::shared().set_screen(&fresh[0], "1", history_screen(FIND_LINE));
    open_grid(handle, &ids, &fresh, cx)?;
    sleep(HISTORY_PARSED, cx).await;
    let terminal = opened(&fresh[0], cx)?;
    let scan = cx.update(|cx| terminal.update(cx, |pane, cx| pane.find(FIND_TERM, cx)));
    let mut scan = scan.ok_or_else(|| anyhow!("{FIND_TERM} is no search"))?;
    let mut last = Instant::now();
    let mut worst = Duration::ZERO;
    let found = loop {
        // A frame is asked for: a quiet window would give none, and a stall needs frames to show.
        in_window(handle, cx, |window, _| window.refresh())?;
        let frame = drawn_when(handle, cx, any_frame(0));
        match select(pin!(frame), &mut scan).await {
            Either::Left((Ok((_, drawn)), _)) => {
                worst = worst.max(drawn.saturating_duration_since(last));
                last = drawn;
            }
            Either::Left((Err(error), _)) => return Err(error),
            Either::Right((found, _)) => break found,
        }
    };
    extra.insert("term_find_matches".into(), found.len() as f64);
    cx.update(|cx| terminal.update(cx, |pane, cx| pane.set_matches(found, cx)));
    let until = Instant::now() + FIND_AFTER;
    while let Some(left) = until
        .checked_duration_since(Instant::now())
        .filter(|left| !left.is_zero())
    {
        let Some((_, drawn)) = frame_within(handle, left, cx).await? else {
            break;
        };
        worst = worst.max(drawn.saturating_duration_since(last));
        last = drawn;
    }
    cx.update(|cx| terminal.update(cx, |pane, cx| pane.clear_matches(cx)));
    extra.insert(
        "term_find_stall_max_ms".into(),
        worst.as_secs_f64() * 1000.0,
    );
    back(handle, cx)
}

/// 1,000 tasks, the grid shows 6 panes, and tasks it does not show get events. Draws per event
/// of the window, less those of the quiet window, over the events (`agents_grid_draws_per_event`),
/// then the frame that draws the event, median of `GRID_TIMED` (`agents_grid_event_draw_ms`).
pub(crate) async fn grid_events(
    handle: WindowHandle<Root>,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    back(handle, cx)?;
    let fake = fake_daemon::shared();
    fake.grow_tasks(GRID_TASKS, 0);
    sleep(SETTLE, cx).await;
    let (ids, fresh) = candidates(handle, PANES, cx)?;
    open_grid(handle, &ids, &fresh, cx)?;
    sleep(PANES_OPEN, cx).await;
    let others: Vec<String> = ids
        .into_iter()
        .filter(|id| !fresh.contains(id))
        .take(GRID_OTHERS)
        .collect();
    if others.is_empty() {
        return Err(anyhow!("no task is left that the grid does not show"));
    }
    draws::take();
    sleep(QUIET_FOR, cx).await;
    let quiet = draws::take() as f64 / QUIET_FOR.as_secs_f64();
    for event in 0..GRID_EVENTS {
        let title = format!("Bench grid event {event}");
        fake.touch_task(&others[event % others.len()], &title);
        sleep(GRID_EVENT_GAP, cx).await;
    }
    sleep(SETTLE, cx).await;
    let span = GRID_EVENT_GAP * GRID_EVENTS as u32 + SETTLE;
    let drawn = draws::take() as f64 - quiet * span.as_secs_f64();
    let per_event = drawn.max(0.) / GRID_EVENTS as f64;
    extra.insert("agents_grid_draws_per_event".into(), per_event);
    let dashboard = handle.update(cx, |root, _, _| root.dashboard().clone())?;
    let mut runs = Vec::new();
    for event in 0..GRID_TIMED {
        let id = others[event % others.len()].clone();
        let title = format!("Bench grid timed {event}");
        fake.touch_task(&id, &title);
        let view = dashboard.clone();
        let (start, drawn) = drawn_when(handle, cx, move |_, cx| {
            let task = view.read(cx).data.task(&id);
            task.is_some_and(|task| task.title == title)
        })
        .await?;
        runs.push(drawn.saturating_duration_since(start));
        sleep(SETTLE, cx).await;
    }
    extra.insert("agents_grid_event_draw_ms".into(), median_ms(runs));
    back(handle, cx)
}

/// `PARSE_BYTES` of coloured lines into one pane, to the title the last bytes set: the megabytes
/// a second the app takes in, from the feed to the screen (`term_parse_app_mb_s`).
pub(crate) async fn parse_app(
    handle: WindowHandle<Root>,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    back(handle, cx)?;
    let (ids, fresh) = candidates(handle, 1, cx)?;
    let echo = fake_daemon::shared().echo(&fresh[0], "1");
    open_grid(handle, &ids, &fresh, cx)?;
    sleep(PANES_OPEN, cx).await;
    let terminal = opened(&fresh[0], cx)?;
    let line = "\x1b[32m✓\x1b[0m bench line of the parse flow: cargo test -p natamux-app\r\n";
    let mut text = line.repeat(PARSE_BYTES / line.len());
    let _ = write!(text, "\x1b]0;{PARSE_DONE}\x07");
    let bytes = text.len();
    let started = Instant::now();
    cx.update(|cx| terminal.update(cx, |pane, _| pane.type_text(&text)));
    drop(text);
    loop {
        let done = cx.update(|cx| {
            let model = terminal.read(cx).terminal().read(cx);
            model.title() == Some(PARSE_DONE)
        });
        if done {
            break;
        }
        if started.elapsed() > PARSE_WITHIN {
            drop(echo);
            return Err(anyhow!("the pane did not parse its output in time"));
        }
        sleep(Duration::from_millis(2), cx).await;
    }
    let took = started.elapsed().as_secs_f64();
    drop(echo);
    extra.insert(
        "term_parse_app_mb_s".into(),
        bytes as f64 / 1_048_576.0 / took,
    );
    back(handle, cx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_fills_every_row_and_the_status_row_is_the_first() {
        let screen = tui_screen();
        assert!(screen.contains(&format!("\x1b[{TUI_ROWS};1H")));
        assert!(screen.starts_with("\x1b[?1049h"));
        assert!(status_row(3).starts_with("\x1b[1;1H"));
        assert_ne!(status_row(0), status_row(1));
    }

    #[test]
    fn a_history_screen_has_as_many_rows_as_a_pane_keeps() {
        let screen = history_screen("x");
        assert_eq!(
            screen.matches("\r\n").count(),
            scrollback_lines(HISTORY_COLS)
        );
    }
}
