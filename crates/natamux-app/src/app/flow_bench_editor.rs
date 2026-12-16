//! The editor flows of the owner's scale (T-0438, A4), in the editor tab of the reviewed task.
//!
//! `editor_jump_1mb_ms`: Go to Definition (F12) in a file of about 1 MB, from the use of a name
//! to the end of the first frame with the caret on its definition, median. `editor_hover_50000_ms`:
//! a pointer move over a 50,000-line file, to the end of the frame it draws (the move alone when
//! it draws none), median. `editor_find_type_1mb_ms`: a key typed into the find bar of a file of
//! about 1 MB, to the end of the first frame drawn after it, median.
//! `editor_hold_key_50000_frame_*`: a key held down in a 50,000-line file, 30 repeats a second;
//! every frame drawn is a run, and a key slower than the gap is one from the key on.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use gpui::{AsyncApp, Entity, Focusable as _, Keystroke, WindowHandle, point, px};

use super::paced::{drawn_within, frame_within, go_back, median_ms, viewport};
use super::parsed_body;
use crate::app::fake_daemon;
use crate::app::flow_bench::{RUNS, SETTLE, any_frame, drawn_when, in_window, record, sleep};
use crate::app::shots::REVIEWED;
use crate::app::shots_input::{pointer_to, send};
use crate::app::window::Root;
use crate::files::file_editor_body::FileEditorBody;

const ONE_MB_FILE: &str = "bench/one_mb.ts";
/// About 71 bytes a line: a little under 1 MB, the daemon's cap for a file.
const ONE_MB_LINES: usize = 13_000;
const BIG_FILE: &str = "bench/hover_file.ts";
const HOLD_FILE: &str = "bench/hold_file.ts";
const BIG_LINES: usize = 50_000;
/// The use of a name, this many lines below the top of the 1 MB file in the first run, and the
/// step up each run.
const JUMP_FROM: usize = 12_500;
const JUMP_STEP: usize = 500;
const JUMP_WITHIN: Duration = Duration::from_secs(10);
const FIND_QUERY: &str = "return";
const HOVER_MOVES: usize = 40;
/// A move that draws no frame within this counts as the move alone.
const HOVER_FRAME: Duration = Duration::from_millis(100);
const HOLD_FOR: Duration = Duration::from_secs(3);
const HOLD_GAP: Duration = Duration::from_millis(33);
const FIND_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-f"
} else {
    "ctrl-f"
};

/// A function a line, each calling the one above: a name with a definition to jump to.
fn one_mb_text() -> String {
    let mut text = String::from("export function fn1(a: number): number { return a; }\n");
    for line in 2..=ONE_MB_LINES {
        let _ = writeln!(
            text,
            "export function fn{line}(a: number): number {{ return fn{}(a) + {line}; }}",
            line - 1
        );
    }
    text
}

/// The same lines as the typing flows use.
fn numbered_text(lines: usize) -> String {
    (1..=lines).fold(String::new(), |mut text, line| {
        let _ = writeln!(
            text,
            "export const item{line} = {{ id: {line}, name: 'Item {line}' }}"
        );
        text
    })
}

/// The file in the editor tab, parsed and focused.
async fn open_text(
    handle: WindowHandle<Root>,
    path: &str,
    text: String,
    cx: &mut AsyncApp,
) -> Result<Entity<FileEditorBody>> {
    fake_daemon::shared().put_workspace_file(REVIEWED, path, text);
    handle.update(cx, |root, _, cx| {
        root.dashboard().update(cx, |dashboard, cx| {
            dashboard.open(REVIEWED, cx);
            dashboard.set_details_open(false, cx);
            dashboard.open_file(REVIEWED, path, cx);
        });
    })?;
    let body = parsed_body(handle, path, cx).await?;
    in_window(handle, cx, |window, cx| {
        let focus = body.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    })?;
    sleep(SETTLE, cx).await;
    Ok(body)
}

fn key(name: &str) -> Result<Keystroke> {
    Keystroke::parse(name).map_err(|error| anyhow!("{error}"))
}

/// The caret on the use of `fn{line - 1}` in line `line` (1-based), then F12 asked as the shortcut
/// does; the frame that shows the caret on the definition, line `line - 1`, ends the run.
pub(crate) async fn editor_jump(
    handle: WindowHandle<Root>,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    let body = open_text(handle, ONE_MB_FILE, one_mb_text(), cx).await?;
    let editor = handle.update(cx, |root, _, cx| {
        root.workspace_view().read(cx).file_editor(ONE_MB_FILE, cx)
    })?;
    let editor = editor.ok_or_else(|| anyhow!("the editor of {ONE_MB_FILE} is not open"))?;
    // Off by default (T-0468): the jump is timed with the daemon's lookup, as before.
    handle.update(cx, |_, _, cx| crate::files::code_index::set(true, cx))?;
    let mut whole = Vec::new();
    for run in 0..RUNS {
        let line = JUMP_FROM - run * JUMP_STEP;
        let column = call_column(line);
        handle.update(cx, |_, window, cx| {
            body.update(cx, |body, cx| {
                body.go_to(line as u32, Some(column), window, cx)
            })
        })?;
        sleep(SETTLE, cx).await;
        let started = Instant::now();
        handle.update(cx, |_, window, cx| {
            editor.update(cx, |editor, cx| editor.go_to_definition(None, window, cx))
        })?;
        let (view, row) = (body.clone(), line as u32 - 2);
        let (start, drawn) = drawn_within(handle, cx, JUMP_WITHIN, move |_, cx| {
            view.read(cx).view().caret_place(cx).0 == row
        })
        .await?;
        whole.push(drawn.saturating_duration_since(started));
        record(
            "editor_jump_1mb_draw",
            drawn.saturating_duration_since(start),
            cx,
        );
        sleep(SETTLE, cx).await;
    }
    extra.insert("editor_jump_1mb_ms".into(), median_ms(whole));
    go_back(handle, cx)
}

/// The 1-based column one letter into the name that line `line` of the 1 MB file calls.
fn call_column(line: usize) -> u32 {
    let head = format!("export function fn{line}(a: number): number {{ return ");
    head.chars().count() as u32 + 2
}

/// The find bar open, then `FIND_QUERY` typed a key at a time.
pub(crate) async fn editor_find_type(
    handle: WindowHandle<Root>,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    open_text(handle, ONE_MB_FILE, one_mb_text(), cx).await?;
    let open = key(FIND_KEY)?;
    in_window(handle, cx, |window, cx| {
        window.dispatch_keystroke(open, cx);
    })?;
    sleep(SETTLE, cx).await;
    let mut whole = Vec::new();
    for letter in FIND_QUERY.chars() {
        let keystroke = key(&letter.to_string())?;
        let started = Instant::now();
        in_window(handle, cx, |window, cx| {
            window.dispatch_keystroke(keystroke, cx);
        })?;
        let (start, drawn) = drawn_when(handle, cx, any_frame(0)).await?;
        whole.push(drawn.saturating_duration_since(started));
        record(
            "editor_find_type_1mb_draw",
            drawn.saturating_duration_since(start),
            cx,
        );
        sleep(SETTLE, cx).await;
    }
    let escape = key("escape")?;
    in_window(handle, cx, |window, cx| {
        window.dispatch_keystroke(escape, cx);
    })?;
    extra.insert("editor_find_type_1mb_ms".into(), median_ms(whole));
    go_back(handle, cx)
}

/// The pointer moved over a 50,000-line file, `HOVER_MOVES` times.
pub(crate) async fn editor_hover(
    handle: WindowHandle<Root>,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    open_text(handle, BIG_FILE, numbered_text(BIG_LINES), cx).await?;
    let (width, height) = viewport(handle, cx)?;
    let mut runs = Vec::new();
    for step in 0..HOVER_MOVES {
        let across = (step % 10) as f32 / 10.;
        let lower = (step / 10) as f32 / 4.;
        let at = point(
            px(width * (0.4 + 0.5 * across)),
            px(height * (0.2 + 0.6 * lower)),
        );
        let started = Instant::now();
        send(handle, vec![pointer_to(at)], cx);
        let moved = started.elapsed();
        let drawn = frame_within(handle, HOVER_FRAME, cx).await?;
        runs.push(drawn.map_or(moved, |(_, end)| end.saturating_duration_since(started)));
        sleep(Duration::from_millis(30), cx).await;
    }
    extra.insert("editor_hover_50000_ms".into(), median_ms(runs));
    go_back(handle, cx)
}

/// A letter typed again every 33 ms for 3 s in a 50,000-line file, as a held key repeats. Each
/// frame drawn within the gap is a run, from its start to the end of its draw. A key with no
/// frame in its gap is a run from the key to the end of the next frame, as `typing` takes it:
/// else a key slower than the gap would leave no run at all.
pub(crate) async fn editor_hold_key(handle: WindowHandle<Root>, cx: &mut AsyncApp) -> Result<()> {
    const FLOW: &str = "editor_hold_key_50000_frame";
    open_text(handle, HOLD_FILE, numbered_text(BIG_LINES), cx).await?;
    let letter = key("a")?;
    let until = Instant::now() + HOLD_FOR;
    while Instant::now() < until {
        let started = Instant::now();
        let tick_end = started + HOLD_GAP;
        in_window(handle, cx, |window, cx| {
            window.dispatch_keystroke(letter.clone(), cx);
        })?;
        let mut framed = false;
        while let Some(left) = tick_end
            .checked_duration_since(Instant::now())
            .filter(|left| !left.is_zero())
        {
            let Some((start, drawn)) = frame_within(handle, left, cx).await? else {
                break;
            };
            record(FLOW, drawn.saturating_duration_since(start), cx);
            framed = true;
        }
        if !framed {
            let (_, drawn) = drawn_when(handle, cx, any_frame(0)).await?;
            record(FLOW, drawn.saturating_duration_since(started), cx);
        }
    }
    go_back(handle, cx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_one_mb_file_is_under_the_cap_and_each_line_calls_the_one_above() {
        let text = one_mb_text();
        assert!(
            text.len() < 1_000_000 && text.len() > 800_000,
            "{}",
            text.len()
        );
        assert_eq!(text.lines().count(), ONE_MB_LINES);
        let line = text.lines().nth(JUMP_FROM - 1).unwrap_or_default();
        assert!(line.contains(&format!("fn{JUMP_FROM}(a")));
        assert!(line.contains(&format!("return fn{}(a)", JUMP_FROM - 1)));
    }

    #[test]
    fn the_jump_column_is_one_letter_into_the_name_that_is_called() {
        let text = one_mb_text();
        for run in 0..RUNS {
            let line = JUMP_FROM - run * JUMP_STEP;
            let row = text.lines().nth(line - 1).unwrap_or_default();
            let from = call_column(line) as usize - 1;
            let name = format!("fn{}", line - 1);
            assert!(row[from..].starts_with(&name[1..]), "{line}: {row}");
        }
    }
}
