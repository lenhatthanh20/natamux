use natamux_proto::tasks::task::TaskState;

use super::*;

fn task(id: &str, state: TaskState) -> Task {
    Task {
        id: id.into(),
        title: "A task".into(),
        state,
        stage: "implement".into(),
        workspace: Some("/w".into()),
        agent: None,
        parent_id: None,
        repo: None,
        updated_at: "2026-10-22T00:00:00.000Z".into(),
        ..Task::default()
    }
}

#[test]
fn keeps_the_socket_while_the_same_task_stays_live() {
    let running = task("T-1", TaskState::Running);
    let review = task("T-1", TaskState::Review);
    assert!(!needs_new_terminal(Some(&running), &review, true, true));
}

#[test]
fn a_task_that_finishes_drops_its_socket_and_one_that_starts_connects() {
    let running = task("T-1", TaskState::Running);
    let done = task("T-1", TaskState::Done);
    assert!(needs_new_terminal(Some(&running), &done, true, false));
    assert!(needs_new_terminal(Some(&done), &running, false, true));
    assert!(!needs_new_terminal(Some(&done), &done, false, false));
}

#[test]
fn another_task_gets_its_own_socket() {
    let one = task("T-1", TaskState::Running);
    let two = task("T-2", TaskState::Running);
    assert!(needs_new_terminal(Some(&one), &two, true, true));
    assert!(needs_new_terminal(None, &two, false, true));
}

fn list(terminals: &[&str], agents: &[&str]) -> TerminalList {
    TerminalList {
        terminals: terminals.iter().map(|name| name.to_string()).collect(),
        agents: agents.iter().map(|name| name.to_string()).collect(),
        ..TerminalList::default()
    }
}

#[test]
fn opens_the_first_agent_terminal_in_the_daemons_order() {
    let terminals = list(&["5", "1", "2"], &["2", "1"]);
    assert_eq!(first_agent_terminal(Some(&terminals)).as_deref(), Some("1"));
    assert_eq!(
        first_agent_terminal(Some(&list(&[], &["3"]))).as_deref(),
        Some("3")
    );
}

#[test]
fn a_task_with_no_agent_terminal_opens_none() {
    assert_eq!(first_agent_terminal(Some(&list(&["5"], &[]))), None);
    assert_eq!(first_agent_terminal(None), None);
}

#[test]
fn the_strip_waits_200_ms_unless_the_terminal_failed() {
    assert!(!strip_shows(false, Duration::from_millis(150)));
    assert!(strip_shows(false, Duration::from_millis(200)));
    assert!(strip_shows(true, Duration::ZERO));
}

#[test]
fn says_the_exit_code_only_when_it_is_not_0_and_the_task_runs() {
    assert_eq!(
        ended_text(Some(2), false),
        "The terminal ended. Exit code 2."
    );
    assert_eq!(ended_text(Some(0), false), "The terminal ended.");
    assert_eq!(ended_text(Some(2), true), "The terminal ended.");
    assert_eq!(ended_text(None, false), "The terminal ended.");
}

#[test]
fn says_after_how_many_idle_minutes_the_terminal_paused_and_shows_no_strip() {
    assert_eq!(
        paused_text(30),
        "Paused after 30 min idle. Starts again when shown."
    );
    assert_eq!(strip_text(&TerminalStatus::Paused { minutes: 30 }), None);
}

// B-T11: six panes waiting to connect drew a frame per refresh each for 200 ms.
#[test]
fn the_strip_sets_one_timer_for_its_delay() {
    let start = Instant::now();
    let mut wait = StripWait::default();
    assert_eq!(
        wait.poll(false, start),
        (false, Some(Duration::from_millis(200)))
    );
    // Draws in the meantime set no other timer.
    let later = start + Duration::from_millis(50);
    assert_eq!(wait.poll(false, later), (false, None));
    assert_eq!(wait.poll(false, later), (false, None));
    // The timer ran out, also when the clock says a little less.
    wait.due = true;
    assert_eq!(wait.poll(false, later), (true, None));
}

#[test]
fn a_failed_terminal_shows_the_strip_with_no_timer() {
    let mut wait = StripWait::default();
    assert_eq!(wait.poll(true, Instant::now()), (true, None));
}

#[test]
fn a_wait_that_already_passed_shows_the_strip_at_once() {
    let start = Instant::now();
    let mut wait = StripWait {
        since: Some(start),
        ..StripWait::default()
    };
    let at = start + Duration::from_millis(250);
    assert_eq!(wait.poll(false, at), (true, None));
}
