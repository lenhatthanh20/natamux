//! The flows of the long lists: a pick in the Changes tab with 2,000 changed files, and a frame of
//! the Files tree with 5,000 open rows. They run after the other big flows, as they add files to
//! the fake's reviewed task.

use std::collections::BTreeSet;
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow};
use gpui::{AsyncApp, WindowHandle};

use super::super::{MANY_RUNS, RUNS, SETTLE, any_frame, drawn_when, record, sleep};
use crate::app::fake_daemon;
use crate::app::shots::REVIEWED;
use crate::app::window::Root;
use crate::files::file_reads::keep_open_folders;

const CHANGED_FILES: usize = 2_000;
const CHANGED_PREFIX: &str = "bench/many/";
/// With the folder rows, 5,000 rows.
const TREE_FOLDERS: usize = 50;
const TREE_FILES: usize = 99;
const TREE_WAIT: Duration = Duration::from_secs(2);

/// Changes tab with 2,000 changed files: another file picked each run, to the end of the first
/// frame that shows its diff, and that frame's own time from its start
/// (`changes_pick_2000_draw`).
pub(crate) async fn changes_pick(handle: WindowHandle<Root>, cx: &mut AsyncApp) -> Result<()> {
    let fake = fake_daemon::shared();
    fake.put_many_changes(REVIEWED, CHANGED_FILES);
    handle.update(cx, |root, _, cx| {
        root.dashboard().update(cx, |dashboard, cx| {
            dashboard.open_changes(REVIEWED, false, cx)
        });
    })?;
    sleep(Duration::from_secs(1), cx).await;
    let changes = handle.update(cx, |root, _, cx| {
        root.workspace_view().read(cx).changes_view().clone()
    })?;
    // The view already read its list; hand it the one that has the 2,000 files.
    let list = fake
        .list_changes(REVIEWED, false)
        .map_err(|error| anyhow!("{error:?}"))?;
    let paths: Vec<String> = list
        .iter()
        .filter(|entry| entry.path.starts_with(CHANGED_PREFIX))
        .map(|entry| entry.path.clone())
        .collect();
    if paths.len() < RUNS * 2 {
        return Err(anyhow!("the fake has no changed files for the list"));
    }
    handle.update(cx, |_, _, cx| {
        changes.update(cx, |changes, cx| {
            changes.set_list(REVIEWED, Some(list), None, cx)
        })
    })?;
    sleep(SETTLE, cx).await;
    for run in 0..RUNS {
        // Far apart in the list, so each pick is another file.
        let path = paths[(run * 397 + 1) % paths.len()].clone();
        let (view, pick) = (changes.clone(), path.clone());
        handle.update(cx, |_, _, cx| {
            view.update(cx, |view, cx| view.shot_pick(&pick, cx))
        })?;
        let view = changes.clone();
        let (start, drawn) =
            drawn_when(handle, cx, move |_, cx| view.read(cx).shot_shown(&path, cx))
                .await
                .context("the picked file was not shown")?;
        let draw = drawn.saturating_duration_since(start);
        record("changes_pick_2000_draw", draw, cx);
        sleep(SETTLE, cx).await;
    }
    Ok(())
}

/// Files tree with 5,000 open rows: the tree view told to draw again, and the frame's time from
/// its start (`file_tree_5000_frame`), as `board_frame` is taken.
pub(crate) async fn file_tree(handle: WindowHandle<Root>, cx: &mut AsyncApp) -> Result<()> {
    let fake = fake_daemon::shared();
    let mut open = BTreeSet::new();
    for folder in 0..TREE_FOLDERS {
        let name = format!("bulk{folder:02}");
        for file in 0..TREE_FILES {
            let path = format!("{name}/file{file:03}.ts");
            fake.put_workspace_file(REVIEWED, &path, String::new());
        }
        open.insert(name);
    }
    // Read by the tree when it is made: its folders start open.
    cx.update(|cx| keep_open_folders(REVIEWED, &open, cx));
    handle.update(cx, |root, _, cx| {
        root.dashboard().update(cx, |dashboard, cx| {
            dashboard.open(REVIEWED, cx);
            dashboard.show_files(REVIEWED, cx);
            dashboard.set_details_open(true, cx);
        });
    })?;
    // The fake answers each folder read at once; the rows are built from them.
    sleep(TREE_WAIT, cx).await;
    for _ in 0..MANY_RUNS {
        // The tree is a child of the panel, which draws it again when it is told to.
        handle.update(cx, |root, _, cx| {
            root.details_panel().update(cx, |_, cx| cx.notify())
        })?;
        let (start, drawn) = drawn_when(handle, cx, any_frame(0)).await?;
        let frame = drawn.saturating_duration_since(start);
        record("file_tree_5000_frame", frame, cx);
        sleep(SETTLE, cx).await;
    }
    Ok(())
}
