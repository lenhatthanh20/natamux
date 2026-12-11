//! Helpers of the T-0438 flows that send input at a steady pace and look at the frames between
//! the sends: a wheel, a pointer, a key held down, a stream of output.

use std::pin::pin;
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use futures::channel::oneshot;
use futures::future::{Either, select};
use gpui::{App, AsyncApp, Bounds, Pixels, Point, Window, WindowHandle, point};
use natamux_proto::workspaces::workspace::ChangeEntry;

use super::super::{any_frame, drawn_when, in_window, record};
use crate::app::fake_daemon;
use crate::app::window::Root;
use crate::workspaces::wrap_up_rules::is_finished_state;

/// Runs `step` every `gap` for `span`. Every frame drawn between two steps is one run of `flow`:
/// its start to the end of its draw. A step that changes nothing on screen gives no frame.
pub(crate) async fn paced(
    handle: WindowHandle<Root>,
    flow: &str,
    span: Duration,
    gap: Duration,
    mut step: impl FnMut(usize, &mut AsyncApp) -> Result<()>,
    cx: &mut AsyncApp,
) -> Result<()> {
    let until = Instant::now() + span;
    let mut index = 0;
    while Instant::now() < until {
        let tick_end = Instant::now() + gap;
        step(index, cx)?;
        index += 1;
        while let Some(left) = tick_end
            .checked_duration_since(Instant::now())
            .filter(|left| !left.is_zero())
        {
            match frame_within(handle, left, cx).await? {
                Some((start, drawn)) => record(flow, drawn.saturating_duration_since(start), cx),
                None => break,
            }
        }
    }
    Ok(())
}

/// The start and the end of the next frame's draw, or None when `within` passes first.
pub(crate) async fn frame_within(
    handle: WindowHandle<Root>,
    within: Duration,
    cx: &mut AsyncApp,
) -> Result<Option<(Instant, Instant)>> {
    let timer = cx.background_executor().timer(within);
    let frame = drawn_when(handle, cx, any_frame(0));
    match select(pin!(frame), pin!(timer)).await {
        Either::Left((done, _)) => done.map(Some),
        Either::Right(_) => Ok(None),
    }
}

/// Frames to look at for the change, at most: a big view can keep the main thread for seconds.
const MANY_FRAMES: u32 = 6_000;

/// The start of the first frame that begins with `ready` true, and the end of its draw, as
/// `drawn_when` takes them, but waiting up to `wait`: a 100,000-line diff may take seconds.
pub(crate) async fn drawn_within(
    handle: WindowHandle<Root>,
    cx: &mut AsyncApp,
    wait: Duration,
    ready: impl Fn(&mut Window, &mut App) -> bool + 'static,
) -> Result<(Instant, Instant)> {
    let (sender, receiver) = oneshot::channel();
    let ready: Ready = Rc::new(ready);
    in_window(handle, cx, |window, _| {
        watch(window, ready, sender, MANY_FRAMES)
    })?;
    let timer = cx.background_executor().timer(wait);
    match select(pin!(receiver), pin!(timer)).await {
        Either::Left((Ok(times), _)) => Ok(times),
        _ => Err(anyhow!("no frame showed the change")),
    }
}

/// The check a watched frame runs at its start.
type Ready = Rc<dyn Fn(&mut Window, &mut App) -> bool>;

/// Looks at each frame's start until `ready`; the window draws again meanwhile.
fn watch(window: &mut Window, ready: Ready, done: oneshot::Sender<(Instant, Instant)>, left: u32) {
    window.on_next_frame(move |window, cx| {
        if ready(window, cx) {
            let start = Instant::now();
            // Frame callbacks run before the frame's draw; this task runs after it.
            cx.spawn(async move |_| {
                done.send((start, Instant::now())).ok();
            })
            .detach();
        } else if left > 0 {
            window.refresh();
            watch(window, ready, done, left - 1);
        }
    });
}

/// The dashboard back from a task, to the table or the board.
pub(crate) fn go_back(handle: WindowHandle<Root>, cx: &mut AsyncApp) -> Result<()> {
    handle.update(cx, |root, _, cx| {
        root.dashboard()
            .update(cx, |dashboard, cx| dashboard.back(cx));
    })
}

/// The heaviest frame (start to the end of its draw) that is drawn within `window` from now.
pub(crate) async fn heaviest_within(
    handle: WindowHandle<Root>,
    window: Duration,
    cx: &mut AsyncApp,
) -> Duration {
    let started = Instant::now();
    let mut heaviest = Duration::ZERO;
    while let Some(left) = window
        .checked_sub(started.elapsed())
        .filter(|left| !left.is_zero())
    {
        match frame_within(handle, left, cx).await {
            Ok(Some((start, drawn))) => {
                heaviest = heaviest.max(drawn.saturating_duration_since(start));
            }
            _ => break,
        }
    }
    heaviest
}

/// The task that has `path` among its changed files: the one an earlier flow filled.
pub(crate) fn task_with(
    handle: WindowHandle<Root>,
    path: &str,
    cx: &mut AsyncApp,
) -> Result<Option<String>> {
    let fake = fake_daemon::shared();
    let ids = handle.update(cx, |root, _, cx| {
        let tasks = &root.dashboard().read(cx).data.tasks;
        tasks.iter().map(|task| task.id.clone()).collect::<Vec<_>>()
    })?;
    Ok(ids.into_iter().find(|id| fake.file_diff(id, path).is_ok()))
}

/// Few changed files, and none of an earlier flow of the owner's scale (they are in `bench/`).
fn is_free(list: &[ChangeEntry]) -> bool {
    list.len() < 50 && list.iter().all(|entry| !entry.path.starts_with("bench/"))
}

/// The first task that works in a workspace, is not finished, is none of `skip`, and has few
/// changed files: a flow of the owner's scale fills it, and the rows of the older flows keep the
/// tasks they had.
pub(crate) fn spare_task(
    handle: WindowHandle<Root>,
    skip: &[&str],
    cx: &mut AsyncApp,
) -> Result<String> {
    let fake = fake_daemon::shared();
    let ids = handle.update(cx, |root, _, cx| {
        let tasks = &root.dashboard().read(cx).data.tasks;
        let open = tasks
            .iter()
            .filter(|task| task.workspace.is_some() && !is_finished_state(task.state));
        open.map(|task| task.id.clone()).collect::<Vec<_>>()
    })?;
    ids.into_iter()
        .filter(|id| !skip.contains(&id.as_str()))
        .find(|id| {
            fake.list_changes(id, false)
                .is_ok_and(|list| is_free(&list))
        })
        .ok_or_else(|| anyhow!("no task is free for the flow"))
}

/// The middle value of the runs, in ms. 0 for no run.
pub(crate) fn median_ms(mut runs: Vec<Duration>) -> f64 {
    runs.sort();
    runs.get(runs.len() / 2)
        .map_or(0., |run| run.as_secs_f64() * 1000.0)
}

/// The window's size in pixels.
pub(crate) fn viewport(handle: WindowHandle<Root>, cx: &mut AsyncApp) -> Result<(f32, f32)> {
    in_window(handle, cx, |window, _| {
        let size = window.viewport_size();
        (f32::from(size.width), f32::from(size.height))
    })
}

pub(crate) fn center_of(area: Bounds<Pixels>) -> Point<Pixels> {
    point(
        area.origin.x + area.size.width / 2.,
        area.origin.y + area.size.height / 2.,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_median_is_the_middle_run() {
        let runs = [30, 10, 20].map(Duration::from_millis).to_vec();
        assert_eq!(median_ms(runs), 20.0);
        assert_eq!(median_ms(Vec::new()), 0.0);
    }

    #[test]
    fn a_task_with_a_bench_file_or_a_long_list_is_not_free() {
        let entry = |path: &str| ChangeEntry {
            path: path.to_owned(),
            status: natamux_proto::workspaces::changes::ChangeStatus::Modified,
            original_path: None,
            added: None,
            removed: None,
        };
        assert!(is_free(&[entry("src/a.ts")]));
        assert!(!is_free(&[entry("bench/names.txt")]));
        let long: Vec<ChangeEntry> = (0..50).map(|n| entry(&format!("src/{n}.ts"))).collect();
        assert!(!is_free(&long));
    }
}
