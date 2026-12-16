//! T-0438 rows of the daemon that need no big repository: the start of the code index with 40
//! projects and 400 tasks, the dependency check of a stage start with 5,000 tasks, and the
//! processes of the PR watcher when 300 agents stop at once.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use natamux_daemon::github::pull_request_watcher::{
    CwdOf, Log, PullRequestWatcher, PullRequestWatcherOptions,
};
use natamux_daemon::projects::repos::Repos;
use natamux_daemon::shared::event_bus::{DaemonMessage, EventBus};
use natamux_daemon::shared::jobs::{Jobs, system_clock};
use natamux_daemon::shared::scheduler::Scheduler;
use natamux_daemon::tasks::records::WorkspaceChange;
use natamux_daemon::tasks::service::{TaskService, TaskServiceOptions};
use natamux_daemon::workspaces::service::{WorkspaceOptions, WorkspaceService};
use natamux_git::exec::spawn_count;
use natamux_git::gh::RunGh;
use natamux_git::test_support::{TempDir, test_repo};
use natamux_proto::events::task_event::TaskEvent;
use natamux_store::task_index::TaskIndex;
use serde_json::{Map, Value, json};

use super::{Rows, loads, ms};

const PROJECTS: usize = 40;
const INDEX_TASKS: usize = 400;
const WATCHED: usize = 300;

pub fn rows() -> Rows {
    let mut rows = Rows::new();
    rows.extend(super::guarded("index_all_start", index_all_start));
    rows.extend(super::guarded("start_agent_5000", start_agent_5000));
    rows.extend(super::guarded("pr_watch_burst", pr_watch_burst));
    rows
}

fn task_service(data: &Path) -> TaskService {
    let tasks = TaskService::new(TaskServiceOptions {
        data_dir: data.to_path_buf(),
        index: TaskIndex::open(Path::new(":memory:")).unwrap(),
        bus: EventBus::new(),
        now: None,
        settings_of: None,
        clock: None,
    });
    tasks.init().unwrap();
    tasks
}

/// The call time of `index_all` with 40 projects and 400 tasks: it must return without reading the
/// project and task lists. The tasks have no workspace and the projects no files, so the build
/// thread that follows is short and leaves nothing for the next rows.
fn index_all_start() -> Rows {
    let root = TempDir::new("index-all");
    let data = root.path().join("data");
    fs::create_dir(&data).unwrap();
    let projects: Vec<Value> = (0..PROJECTS)
        .map(|number| {
            let dir = root.path().join(format!("project-{number}"));
            fs::create_dir(&dir).unwrap();
            json!({ "id": format!("p{number}"), "name": format!("p{number}"), "path": dir })
        })
        .collect();
    fs::write(data.join("repos.json"), Value::Array(projects).to_string()).unwrap();
    let tasks = task_service(&data);
    for number in 0..INDEX_TASKS {
        let repo = format!("p{}", number % PROJECTS);
        let input = json!({ "title": format!("Task {number}"), "repo": repo });
        tasks.create_task(Some(&input), &[], true).unwrap();
    }
    let mut options = WorkspaceOptions::new(
        data.clone(),
        root.path().join("worktrees"),
        tasks.clone(),
        Repos::new(&data, system_clock()),
        EventBus::new(),
        Arc::new(Jobs::new(None, system_clock())),
        Scheduler::manual(),
    );
    options.index_in_background = true;
    // The marker of the index switch (T-0468): without it `index_all` does nothing.
    fs::create_dir(data.join("symbols")).unwrap();
    fs::write(data.join("symbols/on"), "").unwrap();
    let service = WorkspaceService::new(options);
    let start = Instant::now();
    service.index_all();
    let took = start.elapsed();
    service.settle_for(Duration::from_secs(10));
    tasks.close();
    Rows::from_iter([("index_all_start_ms".to_string(), json!(ms(took)))])
}

/// The dependency check of a stage start with 5,000 tasks in the store: p50 of `blockers`, which
/// the stage runner calls before it starts an agent. The runner itself needs terminals and an
/// agent runner, which would add their own cost to this row.
fn start_agent_5000() -> Rows {
    let (tasks, dir, _bus) = loads::big_store();
    let task = tasks.get_task("T-2500").unwrap();
    let mut times: Vec<Duration> = (0..21)
        .map(|_| {
            let start = Instant::now();
            std::hint::black_box(tasks.blockers(&task).unwrap());
            start.elapsed()
        })
        .collect();
    times.sort();
    tasks.close();
    fs::remove_dir_all(&dir).ok();
    Rows::from_iter([("start_agent_5000_ms".to_string(), json!(ms(times[10])))])
}

fn stopped(task: &natamux_proto::tasks::task::Task) -> DaemonMessage {
    DaemonMessage::TaskUpdated {
        task: task.clone().into(),
        event: TaskEvent {
            task_id: task.id.clone(),
            source: "system".into(),
            kind: "agent.finished".into(),
            at: "2026-10-24T09:00:00.000Z".into(),
            payload: Map::new(),
        },
        accepted: true,
        moved: None,
    }
}

/// Processes the PR watcher starts when 300 agents finish at once: the calls of the fake gh and
/// the git processes of the watcher. No timer runs, so only the events start work.
fn pr_watch_burst() -> Rows {
    let (root, repo) = test_repo();
    let data = root.path().join("data");
    fs::create_dir(&data).unwrap();
    let tasks = task_service(&data);
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    let gh: RunGh = Arc::new(move |_, _| {
        counter.fetch_add(1, Ordering::SeqCst);
        Ok("[]".to_string())
    });
    let cwd_of: CwdOf = Arc::new(|_| "/repo".to_string());
    let log: Log = Arc::new(|_| {});
    let bus = EventBus::new();
    let scheduler = Scheduler::manual();
    let mut options = PullRequestWatcherOptions::new(tasks.clone(), cwd_of, gh, scheduler);
    options.log = Some(log);
    options.bus = Some(Arc::clone(&bus));
    let watcher = PullRequestWatcher::new(options);
    watcher.start();
    watcher.settle();
    let watched: Vec<_> = (0..WATCHED)
        .map(|number| {
            let input = json!({ "title": format!("Watched {number}") });
            let task = tasks.create_task(Some(&input), &[], true).unwrap();
            let workspace = repo.join(format!("wt{number}"));
            fs::create_dir(&workspace).unwrap();
            let change = WorkspaceChange {
                workspace: Some(workspace.to_string_lossy().into_owned()),
                branch: Some(format!("natamux/t-{number}")),
            };
            tasks.record_workspace(&task.id, change).unwrap()
        })
        .collect();
    watcher.settle();
    let (spawns, before) = (spawn_count(), calls.load(Ordering::SeqCst));
    for task in &watched {
        bus.publish(stopped(task));
    }
    watcher.settle();
    let processes = (spawn_count() - spawns) as usize + calls.load(Ordering::SeqCst) - before;
    watcher.stop();
    tasks.close();
    Rows::from_iter([("pr_watch_burst_processes".to_string(), json!(processes))])
}
