//! The full snapshot against one of the newest `CATCH_UP_HISTORY_ROWS` rows, at 80 cols as the
//! spec of T-0223 P8 measures it. A catch-up sends the full one again since T-0403 (the short
//! one lost history in the app), so the "full" numbers are its cost; the short one is what the
//! daemon saves to disk for a restart.

use std::sync::Arc;
use std::time::Instant;

use natamux_daemon::terminals::service::AttachOptions;
use natamux_daemon::terminals::types::ClientRef;
use natamux_proto::terminals::history::{CATCH_UP_HISTORY_ROWS, scrollback_lines};
use natamux_screen::Screen;

use super::{Nobody, TASK, emit, history, ms, open, setup, size};

const CATCH_UP_COLS: u16 = 80;
const CATCH_UP_ROWS: u16 = 24;

/// The full snapshot and the short one of a screen whose history is full: (KiB, ms) each.
pub fn catch_up() -> ((f64, f64), (f64, f64)) {
    let mut screen = Screen::new(CATCH_UP_COLS, CATCH_UP_ROWS);
    screen.write(&full_history());
    let start = Instant::now();
    let full = screen.snapshot();
    let full_ms = ms(start.elapsed());
    let start = Instant::now();
    let tail = screen.snapshot_tail(CATCH_UP_HISTORY_ROWS);
    let tail_ms = ms(start.elapsed());
    // The P8 target: the short snapshot is at least 5 times smaller than the full one.
    assert!(
        tail.len() * 5 <= full.len(),
        "the short snapshot is {} bytes of {}",
        tail.len(),
        full.len()
    );
    ((kib(full.len()), full_ms), (kib(tail.len()), tail_ms))
}

fn full_history() -> Vec<u8> {
    let lines = scrollback_lines(CATCH_UP_COLS) + usize::from(CATCH_UP_ROWS);
    let mut text = String::new();
    for index in 0..lines {
        text += &format!("\x1b[3{}m{index:06}\x1b[0m ", index % 8);
        text += &"x".repeat(usize::from(CATCH_UP_COLS) - 12);
        text += "\r\n";
    }
    text.into_bytes()
}

fn kib(bytes: usize) -> f64 {
    (bytes as f64 / 1024.0 * 10.0).round() / 10.0
}

/// The time a new client waits for the snapshot of a full history.
pub fn full_history_snapshot() -> f64 {
    let (service, sinks) = setup();
    open(&service, "1");
    let sink = Arc::clone(&sinks.lock().unwrap()[0]);
    for piece in history().chunks(64 * 1024) {
        emit(&sink, piece);
    }
    service.settled(TASK, "1");
    let client: ClientRef = Arc::new(Nobody);
    let start = Instant::now();
    let detach = service.attach(TASK, client, size(), "1", AttachOptions::default());
    let held = start.elapsed();
    drop(detach);
    service.close_all();
    ms(held)
}
