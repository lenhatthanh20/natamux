//! The file is written on one timer, not on each event (T-0438 B-T10).

use natamux_daemon::terminals::open_shells_write::WRITE_DELAY_MS;
use natamux_daemon::terminals::shell_files::read_open_shells;

use super::fixture::{TempDir, open, plain, setup};

const T: &str = "T-0438";

// Regression: each shell that opened made a folder scan and a file write inside the bus
// delivery, so opening 300 shells wrote the file 300 times.
#[test]
fn a_burst_of_events_writes_the_last_state_once_within_the_delay() {
    let dir = TempDir::new();
    let s = setup(dir.path());
    let names: Vec<String> = (1..=50).map(|number| number.to_string()).collect();

    for name in &names {
        s.terminals.start_shell(T, name);
    }

    assert!(s.writes.lock().unwrap().is_empty());
    assert!(read_open_shells(dir.path(), T).is_empty());
    s.advance(WRITE_DELAY_MS);
    let expected: Vec<_> = names.iter().map(|name| plain(name.as_str())).collect();
    assert_eq!(read_open_shells(dir.path(), T), expected);
    assert_eq!(s.writes.lock().unwrap().len(), 1);
}

#[test]
fn the_stop_writes_the_last_state_at_once() {
    let dir = TempDir::new();
    let s = setup(dir.path());
    s.terminals.start_shell(T, "1");
    s.advance(WRITE_DELAY_MS);
    s.terminals.start_shell(T, "2");
    s.shells.note_launch(T, "2", "codex", Some("x-2"));

    s.shells.stop();

    assert_eq!(
        read_open_shells(dir.path(), T),
        vec![plain("1"), open("2", Some("codex"), Some("x-2"))]
    );
    // Nothing is written after the stop, also when its timer was due.
    let writes = s.writes.lock().unwrap().len();
    s.advance(WRITE_DELAY_MS);
    assert_eq!(s.writes.lock().unwrap().len(), writes);
}

#[test]
fn a_forgotten_task_gets_no_file_from_a_write_that_waited() {
    let dir = TempDir::new();
    let s = setup(dir.path());
    s.terminals.start_shell(T, "1");

    s.publish(natamux_daemon::shared::event_bus::DaemonMessage::TaskDeleted { task_id: T.into() });
    s.advance(WRITE_DELAY_MS);

    assert!(read_open_shells(dir.path(), T).is_empty());
    assert!(s.writes.lock().unwrap().is_empty());
}
