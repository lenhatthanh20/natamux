//! Task messages of the live feed do not wait for a round of reads (T-0437): a stage that ends
//! moves the task, and the Progress tab follows only once the task comes. The diff stats read of
//! a round can take 15-30 s on a big repo.

// Test code: a failed unwrap is a failed test. clippy.toml allows it only inside #[test] fns.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use std::time::{Duration, Instant};

use futures::StreamExt;
use natamux_client::{DashboardEvent, DashboardFeed, LinkStatus};
use support::{FakeDaemon, runtime, tasks_json, within};

/// T-1 in `stage`, newer than the one of `tasks_json`.
fn task_in(stage: &str) -> String {
    format!(
        r#"{{"id":"T-1","title":"Task T-1","stage":"{stage}","updatedAt":"2026-10-23T00:00:00.000Z"}}"#
    )
}

/// The `task.updated` of a stage end, as the daemon writes it (`DaemonMessage::to_json`).
fn moved(stage: &str) -> String {
    let task = task_in(stage);
    format!(r#"{{"kind":"task.updated","task":{task},"accepted":true,"moved":true}}"#)
}

/// The next event that is not a status or a slow read.
async fn next(feed: &mut DashboardFeed) -> DashboardEvent {
    loop {
        match within(feed.events.next()).await.unwrap() {
            DashboardEvent::Status(LinkStatus::Connecting | LinkStatus::Live)
            | DashboardEvent::SlowRead { .. } => {}
            DashboardEvent::Status(status) => panic!("unexpected {status:?}"),
            event => return event,
        }
    }
}

/// The events up to and including the first one `stop` accepts.
async fn until(feed: &mut DashboardFeed, stop: fn(&DashboardEvent) -> bool) -> Vec<DashboardEvent> {
    let mut seen = Vec::new();
    loop {
        let event = next(feed).await;
        let done = stop(&event);
        seen.push(event);
        if done {
            return seen;
        }
    }
}

fn is_diff_stats(event: &DashboardEvent) -> bool {
    matches!(event, DashboardEvent::DiffStats(_))
}

fn is_tasks(event: &DashboardEvent) -> bool {
    matches!(event, DashboardEvent::Tasks(_))
}

fn is_logged(event: &DashboardEvent) -> bool {
    matches!(event, DashboardEvent::TaskLogged { .. })
}

/// The stage of T-1 that each task event brings, a list or one task, in order.
fn stages(seen: &[DashboardEvent]) -> Vec<String> {
    seen.iter()
        .filter_map(|event| match event {
            DashboardEvent::TaskChanged(task) => Some(task.stage.clone()),
            DashboardEvent::Tasks(tasks) => tasks
                .iter()
                .find(|task| task.id == "T-1")
                .map(|task| task.stage.clone()),
            _ => None,
        })
        .collect()
}

/// The bug of T-0437: a stage end waited for the diff stats read of the running round, so the
/// flow of the Progress tab moved 5-30 s late.
#[test]
fn a_moved_task_goes_out_while_the_diff_stats_read_hangs() {
    let rt = runtime();
    let mut daemon = rt.block_on(FakeDaemon::start());
    let client = daemon.client();
    rt.block_on(async {
        let mut feed = client.watch_dashboard();
        let mut conn = daemon.next_events().await;
        until(&mut feed, is_diff_stats).await;

        // The diff stats read hangs, as a slow git behind it does.
        daemon.state(|state| {
            state
                .delays
                .insert("GET /diffstats".into(), Duration::from_secs(3));
        });
        conn.text(r#"{"kind":"workspace.dirty","taskId":"T-1"}"#)
            .await;
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert_eq!(daemon.state(|state| state.count("GET /diffstats")), 2);
        let lists = daemon.state(|state| state.count("GET /tasks"));

        let start = Instant::now();
        conn.text(&moved("review")).await;
        let seen = until(&mut feed, is_logged).await;
        assert!(
            start.elapsed() < Duration::from_millis(500),
            "the task and its log line waited {:?} for the diff stats",
            start.elapsed()
        );
        assert_eq!(stages(&seen), ["review"], "{seen:?}");
        assert!(!seen.iter().any(is_diff_stats), "{seen:?}");

        // After the round, the check read of the list: once.
        let seen = until(&mut feed, is_tasks).await;
        assert!(seen.iter().any(is_diff_stats), "{seen:?}");
        assert_eq!(daemon.state(|state| state.count("GET /tasks")), lists + 1);
    });
}

/// A list read that began before the move answers after the body went out, with the old stage.
/// The app takes a list whole, so the body comes again after the round and puts the new stage
/// back.
#[test]
fn a_list_read_that_answers_after_the_body_does_not_bring_the_old_stage_back() {
    let rt = runtime();
    let mut daemon = rt.block_on(FakeDaemon::start());
    let client = daemon.client();
    rt.block_on(async {
        let mut feed = client.watch_dashboard();
        let mut conn = daemon.next_events().await;
        until(&mut feed, is_diff_stats).await;

        // The list as it was when its read began, and slow.
        daemon.state(|state| {
            state.answer("GET /tasks", "200 OK", &tasks_json(&["T-1"]));
            state
                .delays
                .insert("GET /tasks".into(), Duration::from_secs(1));
        });
        // A body the feed cannot read starts a list read.
        conn.text(r#"{"kind":"task.changed","task":{"id":"T-1"}}"#)
            .await;
        tokio::time::sleep(Duration::from_millis(150)).await;
        conn.text(&moved("review")).await;
        let seen = until(&mut feed, is_tasks).await;
        assert_eq!(stages(&seen), ["review", "implement"], "{seen:?}");

        // From now on the daemon's list has the new stage.
        daemon.state(|state| {
            state.routes.remove("GET /tasks");
            state.delays.remove("GET /tasks");
            state.tasks = format!(r#"{{"tasks":[{}]}}"#, task_in("review"));
        });
        let seen = until(&mut feed, is_tasks).await;
        assert_eq!(stages(&seen), ["review", "review"], "{seen:?}");
    });
}
