use std::time::{Duration, Instant};

use futures::StreamExt;
use futures::executor::block_on;

use super::*;

fn heard(events: &mut UnboundedReceiver<TerminalEvent>) -> Vec<TerminalEvent> {
    let mut heard = Vec::new();
    while let Ok(event) = events.try_recv() {
        heard.push(event);
    }
    heard
}

#[test]
fn a_terminal_with_no_flood_gets_its_screen_and_an_ended_feed() {
    let fake = FakeDaemon::default();
    let mut events = fake.terminal("T-0146", "12");
    assert_eq!(heard(&mut events).len(), 2);
    assert_eq!(block_on(events.next()), None);
}

#[test]
fn a_flooded_terminal_prints_lines_after_its_screen_until_the_flood_ends() {
    let fake = FakeDaemon::default();
    // FLOODS is shared by the test threads: a task no other test opens.
    let flood = fake.flood("T-flood-test", "1", 1_000);
    let mut events = fake.terminal("T-flood-test", "1");
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(flood.sent(), 0, "no line before printing is on");
    flood.set_printing(true);
    let started = Instant::now();
    while flood.sent() < 3 && started.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(1));
    }
    drop(flood);
    let heard = heard(&mut events);
    assert_eq!(
        heard.first(),
        Some(&TerminalEvent::Status(TerminalStatus::Open))
    );
    let mut offset = 0;
    for event in &heard[1..] {
        let TerminalEvent::Output { bytes, end } = event else {
            panic!("not output: {event:?}");
        };
        offset += bytes.len() as u64;
        assert_eq!(*end, Some(offset), "the offsets follow each other");
    }
    assert!(heard.len() >= 5, "open, the screen and 3 lines: {heard:?}");
    assert_eq!(
        block_on(events.next()),
        None,
        "the feed ends with the flood"
    );
}

#[test]
fn an_echoed_terminal_sends_its_input_back_after_its_screen() {
    let fake = FakeDaemon::default();
    let echo = fake.echo("T-echo-test", "1");
    let mut handle = fake.open_terminal("T-echo-test", "1");
    let opened = heard(&mut handle.events);
    let Some(TerminalEvent::Output { end: Some(end), .. }) = opened.last() else {
        panic!("no screen: {opened:?}");
    };
    handle.input("a");
    let echoed = block_on(handle.events.next());
    assert_eq!(
        echoed,
        Some(TerminalEvent::Output {
            bytes: b"a".to_vec(),
            end: Some(end + 1),
        })
    );
    drop(echo);
    assert_eq!(
        block_on(handle.events.next()),
        None,
        "the feed ends with the echo"
    );
}

#[test]
fn an_echoed_terminal_gets_the_status_the_bench_sends() {
    let fake = FakeDaemon::default();
    let echo = fake.echo("T-status-test", "1");
    let mut events = fake.terminal("T-status-test", "1");
    assert_eq!(heard(&mut events).len(), 2);
    echo.send_status(&TerminalStatus::Reconnecting);
    assert_eq!(
        heard(&mut events),
        vec![TerminalEvent::Status(TerminalStatus::Reconnecting)]
    );
}

#[test]
fn input_to_a_terminal_with_no_echo_goes_nowhere() {
    let fake = FakeDaemon::default();
    let mut handle = fake.open_terminal("T-0146", "12");
    handle.input("a");
    assert_eq!(heard(&mut handle.events).len(), 2);
    assert_eq!(block_on(handle.events.next()), None);
}

/// T-0419: demo mode lists the names the stages use, as the daemon does, so New terminal skips
/// them there too.
#[test]
fn a_terminal_list_has_the_names_the_stages_of_its_task_may_use() {
    let fake = FakeDaemon::default();
    let list = fake.list_terminals("T-0146").unwrap();
    assert!(list.reserved.contains(&"1".to_string()));
    assert_eq!(list.reserved, fake.data().reserved_of("T-0146"));

    // T-0139 has no list before: the reopen makes one. It is done and lists no stages, so it
    // gets one here.
    let one = vec![serde_json::json!("implement")];
    fake.data().task_mut("T-0139").unwrap().stages = one;
    fake.reopen_agent("T-0139").unwrap();
    let reopened = fake.list_terminals("T-0139").unwrap();
    assert!(reopened.reserved.contains(&"1".to_string()));
    assert_eq!(reopened.reserved, fake.data().reserved_of("T-0139"));
}
