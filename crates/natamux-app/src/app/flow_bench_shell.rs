//! The app-shell flows of the owner's scale (T-0438, A6): 300 agents started at once, the first
//! 3,000 tasks, the sidebar tree, a task switch, the dashboard events, the Progress view with 50
//! and 100 stages. A row that is a median is one number (`<row>`); a row that is a p95 comes from
//! the flow's own runs (`<flow>_p95_ms`). The first run of each is dropped. The sidebar and input
//! flows of the same scale are in `flow_bench_motion.rs`; this file starts them in order.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use gpui::{AsyncApp, WindowHandle};
use natamux_proto::agents::start::StartAgentInput;
use natamux_proto::tasks::task::TaskState;

use super::super::{MANY_RUNS, RUNS, SETTLE, any_frame, drawn_when, keep_peak, note, sleep};
use super::{AGENT_EVENTS_PER_SECOND, AGENTS, back, event_count, motion, open, task_switch, term};
use crate::app::fake_daemon;
use crate::app::options::bench_scale;
use crate::app::view_state::Layout;
use crate::app::window::Root;
use crate::perf::overlay::Perf;
use crate::perf::stats::{self, percentile};
use crate::sidebar::tree_model::{TreeInput, TreeModel};
use crate::workspaces::wrap_up_rules::is_finished_state;

/// Agents started in one go.
const START_AGENTS: usize = 300;
/// The task list of the 3,000-task rows, and the stages of its pipelines.
const TASKS: usize = 3_000;
const STAGES: usize = 50;
const MANY_STAGES: usize = 100;
/// The dashboard events are timed this long.
const EVENTS_FOR: Duration = Duration::from_secs(5);
/// Tasks the details flow opens in turn.
const DETAIL_TASKS: usize = 8;

fn ms(took: Duration) -> f64 {
    took.as_secs_f64() * 1000.0
}

/// The median of `runs` in ms.
fn median_ms(mut runs: Vec<Duration>) -> f64 {
    runs.sort();
    ms(percentile(&runs, 0.5))
}

/// Starts 300 agents with one call each, to the end of the first frame that shows the last one
/// running (`start_300_agents_ms`). Each call sends the whole task list, as the fake always does.
pub(super) async fn start_300_agents(
    handle: WindowHandle<Root>,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    back(handle, cx)?;
    let (ids, dashboard) = handle.update(cx, |root, _, cx| {
        let dashboard = root.dashboard().clone();
        let tasks = &dashboard.read(cx).data.tasks;
        let idle = tasks.iter().filter(|task| {
            !matches!(
                task.state,
                TaskState::Running | TaskState::Done | TaskState::Cancelled
            )
        });
        let ids: Vec<String> = idle
            .take(START_AGENTS)
            .map(|task| task.id.clone())
            .collect();
        (ids, dashboard)
    })?;
    let last = match ids.last() {
        Some(last) if ids.len() == START_AGENTS => last.clone(),
        _ => return Err(anyhow!("only {} tasks can start an agent", ids.len())),
    };
    let fake = fake_daemon::shared();
    let started = Instant::now();
    for id in &ids {
        let input = StartAgentInput {
            agent: Some("codex".into()),
            ..StartAgentInput::default()
        };
        fake.start_agent(id, input)
            .map_err(|error| anyhow!("{error:?}"))?;
    }
    let (_, drawn) = drawn_when(handle, cx, move |_, cx| {
        let task = dashboard.read(cx).data.task(&last);
        task.is_some_and(|task| task.state == TaskState::Running)
    })
    .await?;
    extra.insert(
        "start_300_agents_ms".into(),
        ms(drawn.saturating_duration_since(started)),
    );
    sleep(SETTLE, cx).await;
    Ok(())
}

/// The list grows to 3,000 tasks: the time to the end of the first frame that has them all
/// (`first_data_3000_ms`).
async fn first_data(
    handle: WindowHandle<Root>,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    let dashboard = handle.update(cx, |root, _, _| root.dashboard().clone())?;
    let started = Instant::now();
    fake_daemon::shared().grow_tasks(TASKS, 0);
    let (_, drawn) = drawn_when(handle, cx, move |_, cx| {
        dashboard.read(cx).data.tasks.len() >= TASKS
    })
    .await?;
    extra.insert(
        "first_data_3000_ms".into(),
        ms(drawn.saturating_duration_since(started)),
    );
    Ok(())
}

/// The sidebar tree built from the dashboard's data, off the screen (`tree_build_3000x50_ms`).
async fn tree_build(
    handle: WindowHandle<Root>,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    let mut runs = Vec::new();
    for _ in 0..RUNS {
        let took = handle.update(cx, |root, _, cx| {
            let dashboard = root.dashboard().read(cx);
            let data = &dashboard.data;
            let view = dashboard.view();
            let started = Instant::now();
            let model = TreeModel::build(&TreeInput {
                repos: &data.repos,
                tasks: &data.tasks,
                filter: &dashboard.filter,
                current_id: None,
                held_id: None,
                held_state: None,
                pinned: &view.pinned,
                sort: view.sidebar_sort,
                folds: &view.folds,
                terminals: &data.terminals,
            });
            let took = started.elapsed();
            // Used, so the build cannot be dropped as unused.
            std::hint::black_box(model.lines.len());
            took
        })?;
        runs.push(took);
    }
    extra.insert("tree_build_3000x50_ms".into(), median_ms(runs));
    Ok(())
}

/// The UI-thread time of a dashboard event with 3,000 tasks, from the `Dashboard::watch` timer
/// (`event_ui_3000_p95_us`). Its samples leave the `event_ui` runs of the 200-task flow alone.
async fn event_ui_3000(
    handle: WindowHandle<Root>,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    back(handle, cx)?;
    sleep(SETTLE, cx).await;
    let before = event_count(cx);
    stats::time_events(true);
    let agents = fake_daemon::shared().start_agents(AGENTS, AGENT_EVENTS_PER_SECOND);
    sleep(EVENTS_FOR, cx).await;
    drop(agents);
    sleep(SETTLE, cx).await;
    stats::time_events(false);
    let mut runs = cx.update(|cx| {
        let flows = &mut cx.global_mut::<Perf>().stats.flows;
        let all = flows.entry(super::super::EVENT_UI.into()).or_default();
        all.split_off(before.min(all.len()))
    });
    if runs.is_empty() {
        return Err(anyhow!("no dashboard event came from the fake agents"));
    }
    runs.sort();
    extra.insert(
        "event_ui_3000_p95_us".into(),
        percentile(&runs, 0.95).as_secs_f64() * 1e6,
    );
    Ok(())
}

/// One task change to the end of the first frame that shows its new title, with 3,000 tasks in
/// the list (`list_event_3000_ms`).
async fn list_event(
    handle: WindowHandle<Root>,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    back(handle, cx)?;
    let (id, dashboard) = handle.update(cx, |root, _, cx| {
        let dashboard = root.dashboard().clone();
        let id = dashboard
            .read(cx)
            .data
            .tasks
            .first()
            .map(|task| task.id.clone());
        (id, dashboard)
    })?;
    let id = id.ok_or_else(|| anyhow!("the list is empty"))?;
    let mut runs = Vec::new();
    for run in 0..=MANY_RUNS / 3 {
        let title = format!("Bench list event {run}");
        let started = Instant::now();
        if !fake_daemon::shared().touch_task(&id, &title) {
            return Err(anyhow!("the fake has no task {id}"));
        }
        let (dashboard, id) = (dashboard.clone(), id.clone());
        let (_, drawn) = drawn_when(handle, cx, move |_, cx| {
            let task = dashboard.read(cx).data.task(&id);
            task.is_some_and(|task| task.title == title)
        })
        .await?;
        if run > 0 {
            runs.push(drawn.saturating_duration_since(started));
        }
        sleep(SETTLE, cx).await;
    }
    extra.insert("list_event_3000_ms".into(), median_ms(runs));
    Ok(())
}

/// The frame that switches the task table to the Progress view, with 3,000 tasks of 50 stages
/// (`progress_frame_3000x50_ms`).
async fn progress_frame(
    handle: WindowHandle<Root>,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    let mut runs = Vec::new();
    for run in 0..=RUNS {
        set_layout(handle, Layout::Table, cx)?;
        sleep(SETTLE, cx).await;
        set_layout(handle, Layout::Progress, cx)?;
        let (start, drawn) = drawn_when(handle, cx, any_frame(0)).await?;
        if run > 0 {
            runs.push(drawn.saturating_duration_since(start));
        }
    }
    extra.insert("progress_frame_3000x50_ms".into(), median_ms(runs));
    set_layout(handle, Layout::Table, cx)
}

fn set_layout(handle: WindowHandle<Root>, layout: Layout, cx: &mut AsyncApp) -> Result<()> {
    handle.update(cx, |root, _, cx| {
        root.dashboard()
            .update(cx, |dashboard, cx| dashboard.set_layout(layout, cx));
    })
}

/// The frame that shows a task with a 100-stage pipeline, to its change list
/// (`details_progress_100stages_frame_ms`): the details panel draws the whole pipeline.
async fn details_progress(
    handle: WindowHandle<Root>,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    let ids = handle.update(cx, |root, _, cx| {
        let tasks = &root.dashboard().read(cx).data.tasks;
        let open = tasks
            .iter()
            .filter(|task| task.workspace.is_some() && !is_finished_state(task.state));
        open.map(|task| task.id.clone()).collect::<Vec<_>>()
    })?;
    if ids.len() <= DETAIL_TASKS {
        return Err(anyhow!("only {} tasks have a workspace", ids.len()));
    }
    let workspace = handle.update(cx, |root, _, _| root.workspace_view().clone())?;
    let mut runs = Vec::new();
    for run in 0..=DETAIL_TASKS {
        back(handle, cx)?;
        sleep(SETTLE, cx).await;
        // The last tasks of the list are grown ones, with 100 stages.
        let id = ids
            .iter()
            .rev()
            .nth(run)
            .ok_or_else(|| anyhow!("too few tasks"))?;
        open(handle, id, cx)?;
        let workspace = workspace.clone();
        let (start, drawn) = drawn_when(handle, cx, move |_, cx| {
            workspace.read(cx).current_changes().is_some()
        })
        .await?;
        if run > 0 {
            runs.push(drawn.saturating_duration_since(start));
        }
    }
    extra.insert(
        "details_progress_100stages_frame_ms".into(),
        median_ms(runs),
    );
    back(handle, cx)
}

/// Runs every owner's-scale flow of the app shell and the sidebar, in the order that keeps each
/// at its size: the agents first (the fake sends the whole list on each start), then the
/// 1,500-task sidebar flows, then 3,000 tasks with 50 and 100 stages.
pub(super) async fn owner_scale(
    handle: WindowHandle<Root>,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) -> Result<()> {
    // `--bench-projects` and `--bench-stages` replace the sizes; 0 keeps the defaults.
    let (projects, stages) = bench_scale();
    let projects = if projects == 0 {
        motion::PROJECTS
    } else {
        projects
    };
    let (few, many) = if stages == 0 {
        (STAGES, MANY_STAGES)
    } else {
        (stages, stages)
    };
    note(
        "start 300 agents",
        start_300_agents(handle, extra, cx).await,
    );
    note("sidebar scale", motion::prepare(handle, projects, cx).await);
    note("click task row", motion::click_task_row(handle, cx).await);
    note("scroll sidebar", motion::scroll_sidebar(handle, cx).await);
    note(
        "animation of running tasks",
        motion::anim_running(handle, cx).await,
    );
    note("blur sidebar", motion::blur_sidebar(handle, cx).await);
    note("hover diff hunk", motion::hover_diff_hunk(handle, cx).await);
    note("menu open 200", motion::menu_open(handle, extra, cx).await);
    note("focus gain", term::focus_gain(handle, extra, cx).await);
    note(
        "reconnect grid",
        term::reconnect_grid(handle, extra, cx).await,
    );
    keep_peak(extra, cx).await;
    note("first data", first_data(handle, extra, cx).await);
    let fake = fake_daemon::shared();
    fake.grow_stages(few);
    sleep(Duration::from_secs(1), cx).await;
    note("tree build", tree_build(handle, extra, cx).await);
    note(
        "task switch 3000x50",
        task_switch(handle, "_3000x50", cx).await,
    );
    note("event UI time 3000", event_ui_3000(handle, extra, cx).await);
    note("list event", list_event(handle, extra, cx).await);
    note("progress frame", progress_frame(handle, extra, cx).await);
    fake.grow_stages(many);
    sleep(Duration::from_secs(1), cx).await;
    note(
        "details progress",
        details_progress(handle, extra, cx).await,
    );
    set_layout(handle, Layout::Progress, cx)?;
    sleep(Duration::from_secs(1), cx).await;
    note(
        "progress pulse",
        motion::idle_frames(handle, "progress_pulse_100_draw", cx).await,
    );
    set_layout(handle, Layout::Table, cx)?;
    keep_peak(extra, cx).await;
    Ok(())
}
