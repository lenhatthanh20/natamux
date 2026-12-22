//! The flows of a 100,000-line diff (T-0438, A3): 1 MB a side, the daemon's cap, and 20,000 hunks
//! of unequal size; a second file where each hunk is a deletion. They run on a spare task.
//!
//! `diff_open_100000_ms` and `diff_open_100000_draw_*`: another file shown first, then the big one
//! picked, to the end of the first frame drawn with it; the `_del` rows are the deletion file.
//! `diff_scroll_100000_frame_*`: the wheel, 60 turns a second. `diff_hover_100000_frame_*`: the
//! pointer over the diff. `diff_update_100000_main_ms`: the fake rewrites one line of the shown
//! file and sends `WorkspaceChanged`; the heaviest frame within 4 s, median of 5 runs.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, anyhow};
use gpui::{AsyncApp, Entity, WindowHandle, point, px};
use natamux_proto::workspaces::changes::{ChangeStatus, FileDiff};

use super::BEFORE_UPDATE;
use super::paced::{
    drawn_within, go_back, heaviest_within, median_ms, paced, spare_task, task_with, viewport,
};
use crate::app::fake_daemon;
use crate::app::flow_bench::{POLL, RUNS, SETTLE, record, sleep};
use crate::app::shots::REVIEWED;
use crate::app::shots_input::{pointer_to, send, wheel};
use crate::app::window::Root;
use crate::git::changes_view::ChangesView;

const HUGE_DIFF: &str = "bench/huge_diff.ts";
const HUGE_DELETES: &str = "bench/huge_deletes.ts";
const HUGE_OTHER: &str = "bench/huge_other.ts";
const HUGE_LINES: usize = 100_000;
/// Groups of 5 lines, one hunk each.
const GROUP: usize = 5;
/// A 100,000-line diff is built and drawn within this.
const OPEN_WITHIN: Duration = Duration::from_secs(60);
const HUGE_UPDATE_WINDOW: Duration = Duration::from_secs(4);
const MOVE_FOR: Duration = Duration::from_secs(4);
const MOVE_GAP: Duration = Duration::from_millis(16);
/// A wheel turn of this many lines; down for this many turns, then up.
const WHEEL_LINES: f32 = 3.;
const WHEEL_TURNS: usize = 150;

fn line(number: usize) -> String {
    format!("l{number}={}", number % 97)
}

fn before_text() -> String {
    (1..=HUGE_LINES).map(|n| line(n) + "\n").collect()
}

/// 20,000 hunks of unequal size: in each group of 5 lines the first 1, 2 or 3 change, and every
/// 4th group also gets a line added after them. The new lines are short, so a side stays under
/// 1 MiB, the daemon's cap.
fn huge_diff() -> (String, String) {
    let mut after = String::new();
    for group in 0..HUGE_LINES / GROUP {
        let changed = 1 + group % 3;
        for at in 1..=GROUP {
            let number = group * GROUP + at;
            if at <= changed {
                after.push_str(&format!("l{number}=c\n"));
            } else {
                after.push_str(&(line(number) + "\n"));
            }
            if at == changed && group.is_multiple_of(4) {
                after.push_str(&format!("a{group}\n"));
            }
        }
    }
    (before_text(), after)
}

/// The deletion-heavy file: in each group of 5 lines the first 2 or 3 are gone, 20,000 hunks.
fn huge_deletes() -> (String, String) {
    let mut after = String::new();
    for group in 0..HUGE_LINES / GROUP {
        let gone = 2 + group % 2;
        for at in gone + 1..=GROUP {
            after.push_str(&(line(group * GROUP + at) + "\n"));
        }
    }
    (before_text(), after)
}

fn modified(path: &str, before: String, after: String) -> FileDiff {
    FileDiff {
        path: path.to_owned(),
        status: ChangeStatus::Modified,
        original: Some(before),
        modified: Some(after),
        binary: false,
        too_large: false,
        content_id: None,
    }
}

/// The spare task with the big files, filled once; its Changes tab open with the list the app
/// read, and the details panel closed so the diff has the room.
async fn huge_view(
    handle: WindowHandle<Root>,
    cx: &mut AsyncApp,
) -> Result<(String, Entity<ChangesView>)> {
    let fake = fake_daemon::shared();
    let id = match task_with(handle, HUGE_DIFF, cx)? {
        Some(id) => id,
        None => {
            let id = spare_task(handle, &[REVIEWED], cx)?;
            let (before, after) = huge_diff();
            fake.put_change(&id, modified(HUGE_DIFF, before, after));
            let (before, after) = huge_deletes();
            fake.put_change(&id, modified(HUGE_DELETES, before, after));
            let small = modified(HUGE_OTHER, "a = 1\n".into(), "a = 2\n".into());
            fake.put_change(&id, small);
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
    handle.update(cx, |_, _, cx| {
        changes.update(cx, |changes, cx| {
            changes.set_list(&id, Some(list), None, cx)
        })
    })?;
    sleep(SETTLE, cx).await;
    Ok((id, changes))
}

/// Picks `path` and waits, polling, until the diff shows.
async fn pick_and_wait(
    handle: WindowHandle<Root>,
    changes: &Entity<ChangesView>,
    path: &str,
    cx: &mut AsyncApp,
) -> Result<()> {
    handle.update(cx, |_, _, cx| {
        changes.update(cx, |changes, cx| changes.shot_pick(path, cx))
    })?;
    let started = Instant::now();
    while !handle.update(cx, |_, _, cx| changes.read(cx).shot_shown(path, cx))? {
        if started.elapsed() > OPEN_WITHIN {
            return Err(anyhow!("{path} was not shown"));
        }
        sleep(POLL, cx).await;
    }
    sleep(SETTLE, cx).await;
    Ok(())
}

/// The big diff picked after a small file, `RUNS` times, for each of the two files: the action to
/// the end of the first frame that shows it (`diff_open_100000_ms`, `diff_open_100000_del_ms`) and
/// that frame from its start (`diff_open_100000_draw_*`, `diff_open_100000_del_draw_*`).
pub(crate) async fn diff_open_100000(
    handle: WindowHandle<Root>,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    let (_, changes) = huge_view(handle, cx).await?;
    for (path, name) in [
        (HUGE_DIFF, "diff_open_100000"),
        (HUGE_DELETES, "diff_open_100000_del"),
    ] {
        let mut whole = Vec::new();
        for _ in 0..RUNS {
            pick_and_wait(handle, &changes, HUGE_OTHER, cx).await?;
            let started = Instant::now();
            handle.update(cx, |_, _, cx| {
                changes.update(cx, |changes, cx| changes.shot_pick(path, cx))
            })?;
            let view = changes.clone();
            let (start, drawn) = drawn_within(handle, cx, OPEN_WITHIN, move |_, cx| {
                view.read(cx).shot_shown(path, cx)
            })
            .await
            .with_context(|| format!("{path} was not shown"))?;
            whole.push(drawn.saturating_duration_since(started));
            record(
                &format!("{name}_draw"),
                drawn.saturating_duration_since(start),
                cx,
            );
            sleep(SETTLE, cx).await;
        }
        extra.insert(format!("{name}_ms"), median_ms(whole));
    }
    go_back(handle, cx)
}

/// The wheel over the shown 100,000-line diff, 60 turns a second for 4 s; every frame drawn is a
/// run of `diff_scroll_100000_frame` (start of the frame to the end of its draw).
pub(crate) async fn diff_scroll_100000(
    handle: WindowHandle<Root>,
    cx: &mut AsyncApp,
) -> Result<()> {
    let (_, changes) = huge_view(handle, cx).await?;
    pick_and_wait(handle, &changes, HUGE_DIFF, cx).await?;
    let (width, height) = viewport(handle, cx)?;
    let at = point(px(width * 0.75), px(height * 0.5));
    let turned = paced(
        handle,
        "diff_scroll_100000_frame",
        MOVE_FOR,
        MOVE_GAP,
        |tick, cx| {
            let down = (tick / WHEEL_TURNS).is_multiple_of(2);
            let lines = if down { -WHEEL_LINES } else { WHEEL_LINES };
            send(handle, wheel(at, lines), cx);
            Ok(())
        },
        cx,
    )
    .await;
    turned?;
    go_back(handle, cx)
}

/// The pointer over the shown 100,000-line diff, a move every 16 ms for 4 s; every frame drawn is
/// a run of `diff_hover_100000_frame`.
pub(crate) async fn diff_hover_100000(handle: WindowHandle<Root>, cx: &mut AsyncApp) -> Result<()> {
    let (_, changes) = huge_view(handle, cx).await?;
    pick_and_wait(handle, &changes, HUGE_DIFF, cx).await?;
    let (width, height) = viewport(handle, cx)?;
    let moved = paced(
        handle,
        "diff_hover_100000_frame",
        MOVE_FOR,
        MOVE_GAP,
        |tick, cx| {
            // Across the diff, then lower, so the pointer passes over many hunks.
            let across = (tick % 50) as f32 / 50.;
            let lower = ((tick / 50) % 10) as f32 / 10.;
            let at = point(
                px(width * (0.5 + 0.45 * across)),
                px(height * (0.2 + 0.6 * lower)),
            );
            send(handle, vec![pointer_to(at)], cx);
            Ok(())
        },
        cx,
    )
    .await;
    moved?;
    go_back(handle, cx)
}

/// A live update of the shown 100,000-line diff (`diff_update_100000_main_ms`).
pub(crate) async fn diff_update_100000(
    handle: WindowHandle<Root>,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    let (id, changes) = huge_view(handle, cx).await?;
    pick_and_wait(handle, &changes, HUGE_DIFF, cx).await?;
    let fake = fake_daemon::shared();
    let mut worst = Vec::new();
    for run in 0..RUNS {
        sleep(BEFORE_UPDATE, cx).await;
        // Another text each run, so the read differs from the shown one.
        let text = format!("touched{run}={run}");
        fake.edit_change_line(&id, HUGE_DIFF, 10 + run, &text);
        worst.push(heaviest_within(handle, HUGE_UPDATE_WINDOW, cx).await);
    }
    extra.insert("diff_update_100000_main_ms".into(), median_ms(worst));
    go_back(handle, cx)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn the_big_diff_has_20000_hunks_and_each_side_is_under_a_megabyte() {
        let (before, after) = huge_diff();
        assert_eq!(before.lines().count(), HUGE_LINES);
        assert!(before.len() < 1_048_576 && after.len() < 1_048_576);
        let old: Vec<&str> = before.lines().collect();
        let (mut hunks, mut inside, mut index) = (0, false, 0);
        for line in after.lines() {
            if old.get(index) == Some(&line) {
                index += 1;
                inside = false;
                continue;
            }
            if !inside {
                hunks += 1;
            }
            inside = true;
            // A line added has no old line; a changed one takes the old line's place.
            if !line.starts_with('a') {
                index += 1;
            }
        }
        assert_eq!(hunks, HUGE_LINES / GROUP);
    }

    #[test]
    fn the_hunks_are_not_all_of_one_size() {
        let (_, after) = huge_diff();
        let changed = after.lines().filter(|line| line.ends_with("=c"));
        // 1, 2 or 3 changed lines in each of the 20,000 groups.
        let changed = changed.count();
        assert!(changed > 39_000 && changed < 41_000, "{changed}");
    }

    #[test]
    fn the_deletion_file_loses_two_or_three_lines_of_every_group() {
        let (before, after) = huge_deletes();
        assert_eq!(after.lines().count(), 50_000);
        let old: HashSet<&str> = before.lines().collect();
        assert!(after.lines().all(|line| old.contains(line)));
    }
}
