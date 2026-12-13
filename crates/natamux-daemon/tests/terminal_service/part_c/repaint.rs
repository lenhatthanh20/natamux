//! T-0446: a program that paints its transcript again after a width change. The daemon's screen
//! takes the repeated rows out of its history, and the clients get the cleaned screen.

use std::sync::Arc;

use natamux_daemon::terminals::service::AttachOptions;
use natamux_daemon::terminals::shells::Detach;
use natamux_daemon::terminals::types::{ClientRef, Frame};
use natamux_proto::terminals::messages::ServerMessage;

use super::util::{MAIN, TASK, daemon_screen, sent_to, since_snapshot};
use crate::support::{
    FakePty, Harness, Recorder, Size, bytes_of, client, controls, screen_of, setup,
};

const WIDE: Size = Size {
    cols: 100,
    rows: 24,
};

fn entry(index: usize) -> String {
    format!("entry {index:03} abcdefghijklmnop")
}

/// The lines 0 to 99 as a program prints them: 77 rows in the history, 23 on the screen.
fn transcript() -> String {
    (0..100)
        .map(|index| format!("{}\r\n", entry(index)))
        .collect()
}

/// What Claude Code's classic renderer writes after a width change: cursor home, every row
/// erased, cursor home, then the lines from 70 on. That is 6 rows more than the screen has, and
/// the lines 70 to 76 are in the history already.
fn repaint() -> String {
    let rows: Vec<String> = (70..100).map(entry).collect();
    format!(
        "\x1b[H{}\x1b[H{}",
        "\x1b[2K\x1b[1B".repeat(24),
        rows.join("\r\r\n")
    )
}

/// Every line once.
fn once() -> Vec<String> {
    (0..100).map(entry).collect()
}

fn snapshots(frames: &[Frame]) -> usize {
    controls(frames)
        .iter()
        .filter(|message| matches!(message, ServerMessage::Snapshot { .. }))
        .count()
}

fn wide_snapshot() -> ServerMessage {
    ServerMessage::Snapshot {
        cols: WIDE.cols,
        rows: WIDE.rows,
    }
}

struct Shell {
    h: Harness,
    pty: FakePty,
    first: Arc<Recorder>,
    first_ref: ClientRef,
    detach: Detach,
    shell_id: String,
}

/// A shell that printed the transcript, then got wider, with one client that saw it all.
fn shell() -> Shell {
    let h = setup();
    let (first, first_ref) = client();
    let detach = h.attach(&first_ref);
    let pty = h.pty(0);
    pty.emit(transcript());
    h.settled(TASK, MAIN);
    h.service.resize(TASK, MAIN, Some(&first_ref), WIDE);
    let shell_id = match first.controls().first() {
        Some(ServerMessage::Hello { shell_id }) => shell_id.clone(),
        other => panic!("No hello came first: {other:?}"),
    };
    Shell {
        h,
        pty,
        first,
        first_ref,
        detach,
        shell_id,
    }
}

fn resume(shell_id: &str, offset: u64) -> AttachOptions {
    AttachOptions {
        shell_id: Some(shell_id.into()),
        offset: Some(offset),
        ..AttachOptions::default()
    }
}

// Acceptance criterion 8.
#[test]
fn a_live_client_gets_the_frames_of_the_repaint_then_the_cleaned_screen() {
    let Shell { h, pty, first, .. } = shell();
    let seen = first.frames().len();

    pty.emit(repaint());
    h.settled(TASK, MAIN);

    let frames = first.frames()[seen..].to_vec();
    let at = frames
        .iter()
        .position(|frame| matches!(frame, Frame::Message(_)))
        .unwrap();
    assert_eq!(bytes_of(&frames[..at]), repaint().as_bytes());
    assert_eq!(frames[at], Frame::Message(wide_snapshot()));
    let end = (transcript().len() + repaint().len()) as u64;
    assert_eq!(
        frames.last(),
        Some(&Frame::Message(ServerMessage::Replayed { offset: end }))
    );
    assert_eq!(snapshots(&frames), 1);
    // Every line once, as on the daemon's screen.
    assert_eq!(screen_of(&since_snapshot(&first.frames()), WIDE), once());
    // Output after it is live again.
    pty.emit("\r\nmore");
    h.settled(TASK, MAIN);
    assert_eq!(snapshots(&first.frames()[seen..]), 1);
    assert!(first.output().ends_with("\r\nmore"));
    let mut lines = once();
    lines.push("more".into());
    assert_eq!(screen_of(&daemon_screen(&h, &[]), WIDE), lines);
}

#[test]
fn a_client_that_comes_back_with_an_offset_from_before_gets_a_snapshot() {
    let Shell {
        h,
        pty,
        first,
        detach,
        shell_id,
        ..
    } = shell();
    let offset = sent_to(&first.frames());
    detach.detach();
    pty.emit(repaint());
    h.settled(TASK, MAIN);

    let (back, back_ref) = client();
    h.attach_to(TASK, &back_ref, WIDE, MAIN, resume(&shell_id, offset));
    h.settled(TASK, MAIN);

    // The frames of the repaint lead to the rows that are gone: the ring forgot them.
    assert_eq!(back.controls()[1], wide_snapshot());
    assert_eq!(back.screen(WIDE), once());
}

#[test]
fn a_parked_client_gets_a_snapshot_when_it_is_shown() {
    let Shell {
        h,
        pty,
        first,
        first_ref,
        ..
    } = shell();
    h.service.visible(TASK, MAIN, &first_ref, false, None, true);
    let seen = first.frames().len();
    pty.emit(repaint());
    h.settled(TASK, MAIN);
    assert_eq!(first.frames().len(), seen);

    h.service.visible(TASK, MAIN, &first_ref, true, None, false);
    h.settled(TASK, MAIN);

    let frames = first.frames()[seen..].to_vec();
    assert_eq!(controls(&frames).first(), Some(&wide_snapshot()));
    assert_eq!(snapshots(&frames), 1);
    assert_eq!(screen_of(&since_snapshot(&first.frames()), WIDE), once());
}

#[test]
fn a_client_that_waits_for_a_snapshot_gets_one_snapshot() {
    let Shell { h, pty, first, .. } = shell();
    // A frame of the program is open: the snapshot of a new client waits for its end.
    pty.emit("\x1b[?2026h");
    let (later, later_ref) = client();
    h.attach_to(TASK, &later_ref, WIDE, MAIN, AttachOptions::default());
    assert_eq!(snapshots(&later.frames()), 0);
    let seen = first.frames().len();

    pty.emit(format!("{}\x1b[?2026l", repaint()));
    h.advance(2);

    assert_eq!(snapshots(&later.frames()), 1);
    assert_eq!(later.screen(WIDE), once());
    assert_eq!(snapshots(&first.frames()[seen..]), 1);
    assert_eq!(screen_of(&since_snapshot(&first.frames()), WIDE), once());
}

// Acceptance criterion 9.
#[test]
fn a_resize_that_repeats_no_rows_sends_no_snapshot_and_keeps_the_ring() {
    let Shell {
        h,
        pty,
        first,
        detach,
        shell_id,
        ..
    } = shell();
    let offset = sent_to(&first.frames());
    let seen = first.frames().len();
    // A shell draws its prompt again: no cursor home, nothing repeated.
    pty.emit("\r\x1b[K$ ");
    h.settled(TASK, MAIN);
    assert_eq!(first.frames()[seen..], [Frame::Bytes("\r\x1b[K$ ".into())]);

    detach.detach();
    let (back, back_ref) = client();
    h.attach_to(TASK, &back_ref, WIDE, MAIN, resume(&shell_id, offset));
    assert_eq!(back.controls()[1], ServerMessage::Resume { offset });
    assert_eq!(back.output(), "\r\x1b[K$ ");
}
