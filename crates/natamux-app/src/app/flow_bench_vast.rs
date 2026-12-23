//! The Changes flows with 20,000 changed files (T-0438, A3). The files go to a spare task, so the
//! rows of the older flows keep their lists.
//!
//! `changes_pick_20000_draw_*`: a far-away file picked in the list;
//! `changes_pick_20000_tree_draw_*` the same in the folder tree. `changes_caret_20000_draw_ms`: a
//! cursor key in the shown diff, the frame's own time, median. `changes_update_20000_main_ms`: the
//! fake rewrites one line of the shown file and sends `WorkspaceChanged`, the heaviest frame
//! within a second, median of 5 runs.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::time::Duration;

use anyhow::{Result, anyhow};
use gpui::{AsyncApp, Entity, Keystroke, WindowHandle};
use natamux_proto::workspaces::changes::{ChangeStatus, FileDiff};

use crate::app::fake_daemon;
use crate::app::flow_bench::big::paced::{heaviest_within, median_ms, spare_task, task_with};
use crate::app::flow_bench::{
    MANY_RUNS, RUNS, SETTLE, any_frame, drawn_when, in_window, record, sleep,
};
use crate::app::shots::REVIEWED;
use crate::app::window::Root;
use crate::git::change_tree::FileViewMode;
use crate::git::changes_view::ChangesView;

const VAST_FILES: usize = 20_000;
const VAST_PREFIX: &str = "bench/vast/";
/// A file of its own with 400 lines and 40 changes, for the caret and the update.
const CARET_FILE: &str = "bench/vast/caret.ts";
const CARET_LINES: usize = 400;
/// The 20,000 rows are built and the first diff read within this.
const LIST_READ: Duration = Duration::from_secs(3);
/// More than the app's read gap, so the read of the changed file starts at once.
const BEFORE_UPDATE: Duration = Duration::from_millis(1_200);
const UPDATE_WINDOW: Duration = Duration::from_secs(1);

/// `CARET_LINES` lines; with `changed`, every 10th line has another value.
fn caret_text(changed: bool) -> String {
    let mut text = String::new();
    for line in 1..=CARET_LINES {
        let value = if changed && line.is_multiple_of(10) {
            line * 5
        } else {
            line
        };
        let _ = writeln!(text, "export const caret{line} = {value};");
    }
    text
}

/// The task with the 20,000 files, filled once; its Changes tab open with the list the app read,
/// and the paths of the 20,000 files.
async fn vast(
    handle: WindowHandle<Root>,
    cx: &mut AsyncApp,
) -> Result<(String, Entity<ChangesView>, Vec<String>)> {
    let fake = fake_daemon::shared();
    let id = match task_with(handle, CARET_FILE, cx)? {
        Some(id) => id,
        None => {
            let id = spare_task(handle, &[REVIEWED], cx)?;
            fake.put_vast_changes(&id, VAST_FILES);
            fake.put_change(
                &id,
                FileDiff {
                    path: CARET_FILE.to_owned(),
                    status: ChangeStatus::Modified,
                    original: Some(caret_text(false)),
                    modified: Some(caret_text(true)),
                    binary: false,
                    too_large: false,
                    content_id: None,
                },
            );
            id
        }
    };
    handle.update(cx, |root, _, cx| {
        root.dashboard().update(cx, |dashboard, cx| {
            dashboard.open_changes(&id, false, cx);
            dashboard.set_details_open(false, cx);
        });
    })?;
    sleep(Duration::from_secs(1), cx).await;
    let changes = handle.update(cx, |root, _, cx| {
        root.workspace_view().read(cx).changes_view().clone()
    })?;
    let list = fake
        .list_changes(&id, false)
        .map_err(|error| anyhow!("{error:?}"))?;
    let paths: Vec<String> = list
        .iter()
        .filter(|entry| entry.path.starts_with(VAST_PREFIX))
        .map(|entry| entry.path.clone())
        .collect();
    if paths.len() < VAST_FILES {
        return Err(anyhow!(
            "the fake has {} of {VAST_FILES} files",
            paths.len()
        ));
    }
    handle.update(cx, |_, _, cx| {
        changes.update(cx, |changes, cx| {
            changes.set_list(&id, Some(list), None, cx)
        })
    })?;
    sleep(LIST_READ, cx).await;
    Ok((id, changes, paths))
}

/// `MANY_RUNS` far-apart files picked one after the other; each run is the frame right after the
/// pick, which draws the list with its new selected row, as `changes_pick_2000_draw` does.
async fn picks(
    handle: WindowHandle<Root>,
    changes: &Entity<ChangesView>,
    paths: &[String],
    flow: &str,
    cx: &mut AsyncApp,
) -> Result<()> {
    for run in 0..MANY_RUNS {
        let pick = paths[(run * 397 + 1) % paths.len()].clone();
        handle.update(cx, |_, _, cx| {
            changes.update(cx, |changes, cx| changes.shot_pick(&pick, cx))
        })?;
        let (start, drawn) = drawn_when(handle, cx, any_frame(0)).await?;
        record(flow, drawn.saturating_duration_since(start), cx);
        sleep(SETTLE, cx).await;
    }
    Ok(())
}

fn set_mode(handle: WindowHandle<Root>, mode: FileViewMode, cx: &mut AsyncApp) -> Result<()> {
    handle.update(cx, |root, _, cx| {
        root.dashboard()
            .update(cx, |dashboard, cx| dashboard.set_changes_view(mode, cx));
    })
}

/// Changes tab with 20,000 changed files: the list, then the folder tree.
pub(crate) async fn changes_pick_20000(
    handle: WindowHandle<Root>,
    cx: &mut AsyncApp,
) -> Result<()> {
    let (_, changes, paths) = vast(handle, cx).await?;
    set_mode(handle, FileViewMode::List, cx)?;
    sleep(SETTLE, cx).await;
    let listed = picks(handle, &changes, &paths, "changes_pick_20000_draw", cx).await;
    set_mode(handle, FileViewMode::Tree, cx)?;
    sleep(LIST_READ, cx).await;
    let treed = picks(handle, &changes, &paths, "changes_pick_20000_tree_draw", cx).await;
    set_mode(handle, FileViewMode::List, cx)?;
    listed?;
    treed
}

/// Shows the caret file, as a pick does, and waits until it is in.
async fn show_caret_file(
    handle: WindowHandle<Root>,
    changes: &Entity<ChangesView>,
    cx: &mut AsyncApp,
) -> Result<()> {
    handle.update(cx, |_, window, cx| {
        changes.update(cx, |changes, cx| {
            changes.shot_change(CARET_FILE, 0, window, cx)
        })
    })?;
    let view = changes.clone();
    drawn_when(handle, cx, move |_, cx| {
        view.read(cx).shot_shown(CARET_FILE, cx)
    })
    .await?;
    sleep(SETTLE, cx).await;
    Ok(())
}

/// A cursor key in the diff of a changed file while the list holds 20,000: the frame's own time,
/// from its start. A caret move must not draw the list again.
pub(crate) async fn changes_caret(
    handle: WindowHandle<Root>,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    let (_, changes, _) = vast(handle, cx).await?;
    show_caret_file(handle, &changes, cx).await?;
    let down = Keystroke::parse("down").map_err(|error| anyhow!("{error}"))?;
    let mut runs = Vec::new();
    for _ in 0..MANY_RUNS {
        in_window(handle, cx, |window, cx| {
            window.dispatch_keystroke(down.clone(), cx)
        })?;
        let (start, drawn) = drawn_when(handle, cx, any_frame(0)).await?;
        runs.push(drawn.saturating_duration_since(start));
        sleep(SETTLE, cx).await;
    }
    extra.insert("changes_caret_20000_draw_ms".into(), median_ms(runs));
    Ok(())
}

/// A live update with 20,000 changed files: the heaviest frame within `UPDATE_WINDOW` of the
/// change, on the main thread, the median of `RUNS` runs.
pub(crate) async fn changes_update(
    handle: WindowHandle<Root>,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    let (id, changes, _) = vast(handle, cx).await?;
    show_caret_file(handle, &changes, cx).await?;
    let fake = fake_daemon::shared();
    let mut worst = Vec::new();
    for run in 0..RUNS {
        sleep(BEFORE_UPDATE, cx).await;
        // Another text each run, so the read differs from the shown one.
        let text = format!("export const touched{run} = {run};");
        fake.edit_change_line(&id, CARET_FILE, 10 + run, &text);
        worst.push(heaviest_within(handle, UPDATE_WINDOW, cx).await);
    }
    extra.insert("changes_update_20000_main_ms".into(), median_ms(worst));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_caret_file_has_its_lines_and_every_10th_one_changed() {
        let (before, after) = (caret_text(false), caret_text(true));
        assert_eq!(before.lines().count(), CARET_LINES);
        assert_eq!(after.lines().count(), CARET_LINES);
        let changed = before.lines().zip(after.lines()).filter(|(a, b)| a != b);
        assert_eq!(changed.count(), CARET_LINES / 10);
    }
}
