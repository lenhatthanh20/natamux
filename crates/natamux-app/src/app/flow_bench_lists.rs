//! The flows of the long lists: a pick in the Changes tab with 2,000 changed files, and a frame of
//! the Files tree with 5,000 open rows. They run after the other big flows, as they add files to
//! the fake's reviewed task. The T-0438 flows are here too: a refresh of the Files tree
//! (`file_tree_refresh_50x5000_ms`), Go to File with 100,000 names (`go_to_file_key_100k_*`) and a
//! cursor key in the sidebar with 3,000 tasks (`sidebar_key_move_3000_ms`). The 20,000-file Changes
//! flows are in `flow_bench_vast.rs`.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use gpui::{AsyncApp, Focusable as _, Keystroke, WindowHandle};
use natamux_proto::workspaces::changes::{ChangeStatus, FileDiff};

use super::super::{MANY_RUNS, RUNS, SETTLE, any_frame, drawn_when, in_window, record, sleep};
use super::paced::{heaviest_within, median_ms, spare_task};
use super::{BEFORE_UPDATE, UPDATE_WINDOW};
use crate::app::fake_daemon;
use crate::app::shots::REVIEWED;
use crate::app::window::Root;
use crate::files::file_picker::open_file_picker;
use crate::files::file_reads::keep_open_folders;

#[path = "flow_bench_vast.rs"]
mod vast;
pub(crate) use vast::{changes_caret, changes_pick_20000, changes_update};

const CHANGED_FILES: usize = 2_000;
const CHANGED_PREFIX: &str = "bench/many/";
/// With the folder rows, 5,000 rows.
const TREE_FOLDERS: usize = 50;
const TREE_FILES: usize = 99;
const TREE_WAIT: Duration = Duration::from_secs(2);
const NAMES: usize = 100_000;
/// Typed a key at a time into Go to File, three times.
const NAME_QUERY: &str = "file04210";
const NAME_ROUNDS: usize = 3;
/// The 100,000 names are listed and ranked within this.
const PICKER_READ: Duration = Duration::from_secs(3);
const SIDEBAR_TASKS: usize = 3_000;
const SIDEBAR_KEYS: usize = 40;

/// Changes tab with 2,000 changed files: another file picked each run, and the time of the next
/// frame from its start (`changes_pick_2000_draw`): the frame that draws the list again.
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
        let pick = paths[(run * 397 + 1) % paths.len()].clone();
        let view = changes.clone();
        handle.update(cx, |_, _, cx| {
            view.update(cx, |view, cx| view.shot_pick(&pick, cx))
        })?;
        // The frame right after the pick draws the list with its new selected row. The frame
        // that shows the diff comes later and draws no list.
        let (start, drawn) = drawn_when(handle, cx, any_frame(0)).await?;
        let draw = drawn.saturating_duration_since(start);
        record("changes_pick_2000_draw", draw, cx);
        sleep(SETTLE, cx).await;
    }
    Ok(())
}

/// The Files tab of the reviewed task with 5,000 rows: 50 open folders. Read and built.
async fn tree_setup(handle: WindowHandle<Root>, cx: &mut AsyncApp) -> Result<()> {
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
    Ok(())
}

/// Files tree with 5,000 open rows: the tree view told to draw again, and the frame's time from
/// its start (`file_tree_5000_frame`), as `board_frame` is taken.
pub(crate) async fn file_tree(handle: WindowHandle<Root>, cx: &mut AsyncApp) -> Result<()> {
    tree_setup(handle, cx).await?;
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

/// A workspace change with the same tree open: the fake tells the workspace changed, as after an
/// agent's write, and the Files tab reads its folders again. The heaviest frame within a second
/// of it (frame start to the end of its draw), median of `RUNS` (`file_tree_refresh_50x5000_ms`).
pub(crate) async fn file_tree_refresh(
    handle: WindowHandle<Root>,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    tree_setup(handle, cx).await?;
    let mut worst = Vec::new();
    for _ in 0..RUNS {
        sleep(BEFORE_UPDATE, cx).await;
        fake_daemon::shared().touch_workspace(REVIEWED);
        worst.push(heaviest_within(handle, UPDATE_WINDOW, cx).await);
    }
    extra.insert("file_tree_refresh_50x5000_ms".into(), median_ms(worst));
    Ok(())
}

fn claim() -> FileDiff {
    FileDiff {
        path: "bench/names.txt".to_owned(),
        status: ChangeStatus::Modified,
        original: Some("a\n".to_owned()),
        modified: Some("b\n".to_owned()),
        binary: false,
        too_large: false,
        content_id: None,
    }
}

/// Go to File with 100,000 names: the query typed a key at a time, `NAME_ROUNDS` times. Per key:
/// the key to the end of the first frame drawn after it (`go_to_file_key_100k_*`), and that
/// frame's own time (`go_to_file_key_100k_draw_*`).
pub(crate) async fn go_to_file_key(handle: WindowHandle<Root>, cx: &mut AsyncApp) -> Result<()> {
    let id = spare_task(handle, &[REVIEWED], cx)?;
    let fake = fake_daemon::shared();
    fake.put_workspace_names(&id, NAMES);
    // A changed file under `bench/` marks the task as taken for the other flows.
    fake.put_change(&id, claim());
    handle.update(cx, |root, _, cx| {
        root.dashboard()
            .update(cx, |dashboard, cx| dashboard.open(&id, cx));
    })?;
    sleep(SETTLE, cx).await;
    let escape = Keystroke::parse("escape").map_err(|error| anyhow!("{error}"))?;
    for _ in 0..NAME_ROUNDS {
        handle.update(cx, |root, window, cx| {
            open_file_picker(root.dashboard(), &id, window, cx)
        })?;
        sleep(PICKER_READ, cx).await;
        for key in NAME_QUERY.chars() {
            let keystroke =
                Keystroke::parse(&key.to_string()).map_err(|error| anyhow!("{error}"))?;
            let started = Instant::now();
            in_window(handle, cx, |window, cx| {
                window.dispatch_keystroke(keystroke, cx);
            })?;
            let (start, drawn) = drawn_when(handle, cx, any_frame(0)).await?;
            let (whole, draw) = (
                drawn.saturating_duration_since(started),
                drawn.saturating_duration_since(start),
            );
            record("go_to_file_key_100k", whole, cx);
            record("go_to_file_key_100k_draw", draw, cx);
            sleep(SETTLE, cx).await;
        }
        in_window(handle, cx, |window, cx| {
            window.dispatch_keystroke(escape.clone(), cx);
        })?;
        sleep(SETTLE, cx).await;
    }
    Ok(())
}

/// The sidebar with 3,000 tasks: the Down key, with the tree focused, to the end of the first
/// frame drawn after it, median of `SIDEBAR_KEYS` keys (`sidebar_key_move_3000_ms`).
pub(crate) async fn sidebar_key_move(
    handle: WindowHandle<Root>,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    handle.update(cx, |root, _, cx| {
        root.dashboard()
            .update(cx, |dashboard, cx| dashboard.back(cx));
    })?;
    fake_daemon::shared().grow_tasks(SIDEBAR_TASKS, 0);
    sleep(Duration::from_secs(2), cx).await;
    handle.update(cx, |root, window, cx| {
        let tree = root.sidebar().read(cx).tree().clone();
        window.focus(&tree.focus_handle(cx), cx);
    })?;
    sleep(SETTLE, cx).await;
    let down = Keystroke::parse("down").map_err(|error| anyhow!("{error}"))?;
    let mut whole = Vec::new();
    for _ in 0..SIDEBAR_KEYS {
        let started = Instant::now();
        in_window(handle, cx, |window, cx| {
            window.dispatch_keystroke(down.clone(), cx);
        })?;
        let (start, drawn) = drawn_when(handle, cx, any_frame(0)).await?;
        whole.push(drawn.saturating_duration_since(started));
        let draw = drawn.saturating_duration_since(start);
        record("sidebar_key_move_3000_draw", draw, cx);
        sleep(Duration::from_millis(100), cx).await;
    }
    extra.insert("sidebar_key_move_3000_ms".into(), median_ms(whole));
    Ok(())
}
