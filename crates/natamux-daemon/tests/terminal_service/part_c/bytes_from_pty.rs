//! `describe('bytes from the pty')`.

use std::sync::{Arc, Mutex};

use natamux_daemon::terminals::limits::{
    HIDDEN_BUDGET_BYTES, OUTPUT_FRAME_BYTES, RESYNC_MAX_WAIT_MS,
};
use natamux_daemon::terminals::service::AttachOptions;
use natamux_proto::terminals::messages::ServerMessage;

use super::util::{MAIN, TASK, Watcher, adv, catch_ups, frame_of};
use crate::support::{SIZE, SetupOptions, bytes_of, client, controls, numbered, setup, setup_with};

#[test]
fn keeps_an_escape_sequence_that_two_reads_split() {
    let h = setup();
    let (watching, watching_ref) = client();
    h.attach(&watching_ref);
    h.settled(TASK, MAIN);
    let pty = h.pty(0);

    pty.emit("\x1b[3");
    pty.emit("1mred\x1b[0m plain\r\n");
    h.settled(TASK, MAIN);

    assert!(watching.output().contains("\x1b[31mred\x1b[0m plain\r\n"));
    let (later, later_ref) = client();
    h.attach(&later_ref);
    h.settled(TASK, MAIN);
    assert_eq!(later.screen(SIZE), ["red plain"]);
}

// Regression (T-0515 M101): the snapshot left out the start of a sequence cut between two reads,
// so a pane that attached there showed the rest as text ("row7G124").
#[test]
fn a_client_that_attaches_inside_an_escape_sequence_gets_all_of_it() {
    let h = setup();
    let (_watching, watching_ref) = client();
    h.attach(&watching_ref);
    h.settled(TASK, MAIN);
    let pty = h.pty(0);

    pty.emit("row\x1b[");
    let (later, later_ref) = client();
    h.attach(&later_ref);
    h.settled(TASK, MAIN);
    pty.emit("7G124");
    h.settled(TASK, MAIN);

    assert_eq!(later.screen(SIZE), ["row   124"]);
}

// Regression (T-0515 M301): the last screen stayed in the history of the daemon and the clients.
#[test]
fn the_clear_of_macos_leaves_nothing_to_scroll_back_to() {
    let h = setup();
    let (watching, watching_ref) = client();
    h.attach(&watching_ref);
    h.settled(TASK, MAIN);
    let pty = h.pty(0);

    pty.emit(numbered(60));
    pty.emit("\x1b[3J\x1b[H\x1b[2J$ ");
    h.settled(TASK, MAIN);

    assert_eq!(watching.screen(SIZE), ["$"]);
    let (later, later_ref) = client();
    h.attach(&later_ref);
    h.settled(TASK, MAIN);
    assert_eq!(later.screen(SIZE), ["$"]);
}

#[test]
fn sends_nothing_for_a_read_that_is_only_the_start_of_a_character() {
    let heard: Arc<Mutex<Vec<String>>> = Arc::default();
    let sink = Arc::clone(&heard);
    let h = setup_with(SetupOptions {
        on_output: Some(Arc::new(move |_task, _terminal, data| {
            sink.lock()
                .unwrap()
                .push(String::from_utf8_lossy(data).into_owned());
        })),
        ..SetupOptions::default()
    });
    let (watching, watching_ref) = client();
    h.attach(&watching_ref);
    h.settled(TASK, MAIN);
    let before = watching.bytes().len();
    let bytes = "中".as_bytes();
    let pty = h.pty(0);

    pty.emit(&bytes[..1]);
    h.settled(TASK, MAIN);
    assert!(heard.lock().unwrap().is_empty());
    assert_eq!(watching.bytes().len(), before);

    pty.emit(&bytes[1..]);
    h.settled(TASK, MAIN);
    assert_eq!(*heard.lock().unwrap(), ["中"]);
    assert_eq!(String::from_utf8_lossy(&watching.bytes()[before..]), "中");
}

#[test]
fn keeps_every_line_of_a_flood_while_hidden_through_a_ring_resume_when_shown() {
    let h = setup();
    let (watching, _detach) = Watcher::attach(&h, MAIN, false);
    adv(&h, &[&watching], 0);
    let pty = h.pty(0);
    let mut printed = String::new();

    // Twice the budget of one window: the second half is dropped while hidden.
    for index in 0..(2 * HIDDEN_BUDGET_BYTES) as usize / OUTPUT_FRAME_BYTES {
        pty.emit(frame_of(index));
        printed.push_str(&frame_of(index));
    }
    adv(&h, &[&watching], RESYNC_MAX_WAIT_MS);
    h.service
        .visible(TASK, MAIN, &watching.client, true, None, false);
    adv(&h, &[&watching], 0);

    let frames = watching.frames();
    assert_eq!(
        catch_ups(&frames),
        [ServerMessage::Resume {
            offset: HIDDEN_BUDGET_BYTES
        }]
    );
    assert_eq!(
        controls(&frames).last(),
        Some(&ServerMessage::Replayed {
            offset: 2 * HIDDEN_BUDGET_BYTES
        })
    );
    let attached = frames
        .iter()
        .position(|frame| {
            matches!(
                frame,
                natamux_daemon::terminals::types::Frame::Message(ServerMessage::Replayed { .. })
            )
        })
        .unwrap();
    let rest = String::from_utf8_lossy(&bytes_of(&frames[attached + 1..])).into_owned();
    assert_eq!(rest, printed);
}

// Test spec 8.5: shells parse in several lanes at once (`parse_lanes`, at least 2); one shell's
// bytes still keep their order.
#[test]
fn a_flood_keeps_its_order_while_other_shells_parse_beside_it() {
    let h = setup();
    let terminals = ["1", "2", "3", "4"];
    let watching: Vec<_> = terminals
        .iter()
        .map(|terminal| {
            let (recorder, client) = client();
            h.attach_to(TASK, &client, SIZE, terminal, AttachOptions::default());
            recorder
        })
        .collect();
    for terminal in terminals {
        h.settled(TASK, terminal);
    }
    watching.iter().for_each(|recorder| recorder.clear());
    // About 320 KiB a shell: under the high water of a client that never acks.
    let printed: Vec<String> = terminals
        .iter()
        .map(|terminal| {
            (0..25_000)
                .map(|line| format!("{terminal}:{line:>8}\r\n"))
                .collect()
        })
        .collect();

    // Reads larger than a turn, so each read takes several turns and the shells' turns mix.
    std::thread::scope(|scope| {
        for (pty, text) in h.ptys().into_iter().zip(&printed) {
            scope.spawn(move || {
                for read in text.as_bytes().chunks(20 * 1024) {
                    pty.emit(read);
                }
            });
        }
    });
    for terminal in terminals {
        h.settled(TASK, terminal);
    }

    for (recorder, text) in watching.iter().zip(&printed) {
        assert!(recorder.output() == *text, "a shell's output changed order");
    }
}
