//! The terminal lists of the live feed have a lane of their own (T-0420): a stage that ends
//! closes its shell and the next one opens a new shell, and the panes follow only once the list
//! is read again. That read must not wait for the other reads, nor for the lists of other tasks.

// Test code: a failed unwrap is a failed test. clippy.toml allows it only inside #[test] fns.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use std::time::{Duration, Instant};

use futures::StreamExt;
use natamux_client::{DashboardEvent, DashboardFeed, LinkStatus};
use natamux_proto::terminals::list::TerminalList;
use support::{FakeDaemon, runtime, within};

fn list_route(task_id: &str) -> String {
    format!("GET /tasks/{task_id}/terminals")
}

fn shells_changed(task_id: &str) -> String {
    format!(r#"{{"kind":"shells.changed","taskId":"{task_id}"}}"#)
}

/// T-1 moved to `stage`. A whole task, as the daemon sends it: the feed takes `moved` from no
/// other.
fn moved(stage: &str) -> String {
    let task = format!(r#"{{"id":"T-1","title":"One","stage":"{stage}","updatedAt":"a"}}"#);
    format!(r#"{{"kind":"task.updated","task":{task},"accepted":true,"moved":true}}"#)
}

fn lists(daemon: &FakeDaemon, task_ids: &[String], names: &str) {
    daemon.state(|state| {
        for id in task_ids {
            let body = format!(r#"{{"terminals":{names}}}"#);
            state.answer(&list_route(id), "200 OK", &body);
        }
    });
}

/// The next terminal list of the feed; everything else is skipped.
async fn next_list(feed: &mut DashboardFeed) -> (String, TerminalList) {
    loop {
        if let DashboardEvent::Terminals { task_id, terminals } =
            within(feed.events.next()).await.unwrap()
        {
            return (task_id, terminals);
        }
    }
}

/// The reads of a connect are over once the diff stats came, the last of them.
async fn connected(feed: &mut DashboardFeed) {
    loop {
        if let DashboardEvent::DiffStats(_) = within(feed.events.next()).await.unwrap() {
            return;
        }
    }
}

fn ids(count: usize) -> Vec<String> {
    (1..=count).map(|n| format!("T-{n}")).collect()
}

/// The bug of T-0420: the list was the last read of a round, so after Approve the pane of the
/// next stage waited for the task list and the diff stats of every task.
#[test]
fn a_shells_change_reads_its_list_while_another_read_hangs() {
    let rt = runtime();
    let mut daemon = rt.block_on(FakeDaemon::start());
    let shown = ids(1);
    lists(&daemon, &shown, r#"["1","13"]"#);
    let client = daemon.client();
    rt.block_on(async {
        let mut feed = client.watch_dashboard();
        let mut conn = daemon.next_events().await;
        connected(&mut feed).await;
        feed.terminals.show(shown.clone());
        next_list(&mut feed).await;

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

        // The stage ended its shell and the next one started.
        lists(&daemon, &shown, r#"["1","14"]"#);
        let start = Instant::now();
        conn.text(&shells_changed("T-1")).await;
        let (task_id, list) = next_list(&mut feed).await;
        assert!(
            start.elapsed() < Duration::from_millis(500),
            "the list waited {:?} for the diff stats",
            start.elapsed()
        );
        assert_eq!(
            (task_id.as_str(), list.terminals),
            ("T-1", vec!["1".into(), "14".into()])
        );
    });
}

#[test]
fn a_shells_change_reads_its_list_while_the_task_list_hangs() {
    let rt = runtime();
    let mut daemon = rt.block_on(FakeDaemon::start());
    let shown = ids(1);
    lists(&daemon, &shown, r#"["1"]"#);
    let client = daemon.client();
    rt.block_on(async {
        let mut feed = client.watch_dashboard();
        let mut conn = daemon.next_events().await;
        connected(&mut feed).await;
        feed.terminals.show(shown.clone());
        next_list(&mut feed).await;

        // An Approve moves the task: the whole task list is read, and here it is slow.
        daemon.state(|state| {
            state
                .delays
                .insert("GET /tasks".into(), Duration::from_secs(3));
        });
        let start = Instant::now();
        conn.text(r#"{"kind":"task.updated","task":{"id":"T-1"},"moved":true}"#)
            .await;
        conn.text(&shells_changed("T-1")).await;
        let (task_id, _) = next_list(&mut feed).await;
        assert!(
            start.elapsed() < Duration::from_millis(500),
            "the list waited {:?} for the task list",
            start.elapsed()
        );
        assert_eq!(task_id, "T-1");
    });
}

/// Regression: Approve gave the next stage to the agent that runs, so no shell changed and no
/// `shells.changed` came. The pane header and the terminal row went on with the stage before.
#[test]
fn a_move_that_changes_no_shell_reads_the_list_too() {
    let rt = runtime();
    let mut daemon = rt.block_on(FakeDaemon::start());
    let on_stage = |daemon: &FakeDaemon, stage: &str| {
        let body = format!(r#"{{"terminals":["1"],"lanes":{{"1":{{"stage":"{stage}"}}}}}}"#);
        daemon.state(|state| state.answer(&list_route("T-1"), "200 OK", &body));
    };
    let stage_of = |list: &TerminalList| list.lanes["1"].stage.clone();
    on_stage(&daemon, "spec");
    let client = daemon.client();
    rt.block_on(async {
        let mut feed = client.watch_dashboard();
        let mut conn = daemon.next_events().await;
        connected(&mut feed).await;
        feed.terminals.show(ids(1));
        let (_, before) = next_list(&mut feed).await;
        assert_eq!(stage_of(&before).as_deref(), Some("spec"));

        on_stage(&daemon, "implement");
        conn.text(&moved("implement")).await;
        let (task_id, after) = next_list(&mut feed).await;
        assert_eq!(task_id, "T-1");
        assert_eq!(stage_of(&after).as_deref(), Some("implement"));
    });
}

#[test]
fn the_lists_of_many_tasks_are_read_at_the_same_time() {
    let rt = runtime();
    let mut daemon = rt.block_on(FakeDaemon::start());
    let shown = ids(10);
    lists(&daemon, &shown, r#"["1"]"#);
    let client = daemon.client();
    rt.block_on(async {
        let mut feed = client.watch_dashboard();
        let mut conn = daemon.next_events().await;
        connected(&mut feed).await;
        feed.terminals.show(shown.clone());
        for _ in &shown {
            next_list(&mut feed).await;
        }

        daemon.state(|state| {
            for id in &shown {
                state
                    .delays
                    .insert(list_route(id), Duration::from_millis(300));
            }
        });
        let start = Instant::now();
        for id in &shown {
            conn.text(&shells_changed(id)).await;
        }
        let mut read = Vec::new();
        for _ in &shown {
            read.push(next_list(&mut feed).await.0);
        }
        // One after the other they take 3 s.
        assert!(
            start.elapsed() < Duration::from_secs(1),
            "ten lists took {:?}",
            start.elapsed()
        );
        read.sort();
        let mut all = shown.clone();
        all.sort();
        assert_eq!(read, all);
    });
}

#[test]
fn changes_while_a_list_is_read_make_one_more_read_with_the_newest_list() {
    let rt = runtime();
    let mut daemon = rt.block_on(FakeDaemon::start());
    let shown = ids(1);
    lists(&daemon, &shown, r#"["1"]"#);
    let client = daemon.client();
    rt.block_on(async {
        let mut feed = client.watch_dashboard();
        let mut conn = daemon.next_events().await;
        connected(&mut feed).await;
        feed.terminals.show(shown.clone());
        next_list(&mut feed).await;

        daemon.state(|state| {
            state
                .delays
                .insert(list_route("T-1"), Duration::from_millis(300));
        });
        conn.text(&shells_changed("T-1")).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        conn.text(&shells_changed("T-1")).await;
        conn.text(&shells_changed("T-1")).await;
        next_list(&mut feed).await;
        // The shell of the next stage opened after the first read answered.
        lists(&daemon, &shown, r#"["1","14"]"#);
        let (_, last) = next_list(&mut feed).await;
        assert_eq!(last.terminals, ["1", "14"]);

        // Nothing more comes.
        let more = tokio::time::timeout(Duration::from_millis(800), next_list(&mut feed)).await;
        assert!(more.is_err(), "one more read: {more:?}");
        assert_eq!(daemon.state(|state| state.count(&list_route("T-1"))), 3);
    });
}

#[test]
fn a_list_read_with_no_answer_is_read_again_and_holds_nothing_else() {
    let rt = runtime();
    let mut daemon = rt.block_on(FakeDaemon::start());
    let shown = ids(2);
    lists(&daemon, &shown, r#"["1"]"#);
    daemon.state(|state| {
        state.drops.insert(list_route("T-1"), 1);
    });
    let client = daemon.client();
    rt.block_on(async {
        let mut feed = client.watch_dashboard();
        let mut conn = daemon.next_events().await;
        connected(&mut feed).await;
        feed.terminals.show(shown.clone());
        // The list of the other task comes, and so does another part.
        assert_eq!(next_list(&mut feed).await.0, "T-2");
        conn.text(r#"{"kind":"repos.changed"}"#).await;
        loop {
            match within(feed.events.next()).await.unwrap() {
                DashboardEvent::Repos { .. } => break,
                DashboardEvent::Status(LinkStatus::Reconnecting(reason)) => {
                    panic!("the link was lost: {reason}")
                }
                _ => {}
            }
        }
        // Then the list that got no answer, after its wait.
        assert_eq!(next_list(&mut feed).await.0, "T-1");
        assert_eq!(daemon.state(|state| state.count(&list_route("T-1"))), 2);
    });
}

#[test]
fn a_list_read_the_daemon_refuses_ends_the_feed() {
    let rt = runtime();
    let mut daemon = rt.block_on(FakeDaemon::start());
    daemon.state(|state| {
        state.answer(
            &list_route("T-1"),
            "401 Unauthorized",
            r#"{"error":"unauthorized"}"#,
        );
    });
    let client = daemon.client();
    rt.block_on(async {
        let mut feed = client.watch_dashboard();
        let _conn = daemon.next_events().await;
        connected(&mut feed).await;
        feed.terminals.show(ids(1));
        loop {
            match within(feed.events.next()).await.unwrap() {
                DashboardEvent::Status(LinkStatus::Refused) => break,
                DashboardEvent::Status(LinkStatus::Reconnecting(reason)) => {
                    panic!("the feed tried again: {reason}")
                }
                _ => {}
            }
        }
    });
}
