//! A shell nobody looks at keeps only its last frame in the ring (T-0438 C-T2): 2 MiB a shell
//! times 300 shells is memory for output no client will ask for. The next attach finds the ring
//! too short and takes a snapshot, as a new client does.

use super::limits::UNWATCHED_TRIM_MS;
use super::types::Session;

/// Starts the count of a shell with no client. Called when the shell starts and when its last
/// client leaves.
pub fn start_unwatched(session: &mut Session) {
    session.unwatched_since = session.now();
    if session.trim_timer.is_none() {
        session.trim_timer = Some(session.later(UNWATCHED_TRIM_MS, trim_when_due));
    }
}

fn trim_when_due(session: &mut Session) {
    session.trim_timer = None;
    if !session.clients.is_empty() {
        return;
    }
    // A client came and left since the timer was set: the count started again.
    let due = session.unwatched_since + UNWATCHED_TRIM_MS;
    let now = session.now();
    if now < due {
        session.trim_timer = Some(session.later(due - now, trim_when_due));
        return;
    }
    trim_ring(session);
    // An idle shell nobody looks at must not keep a copy of its whole history.
    session.kept_snapshot = None;
}

/// True when no client has been attached for UNWATCHED_TRIM_MS: output keeps the ring short.
pub fn unwatched_too_long(session: &Session) -> bool {
    session.clients.is_empty() && session.now() >= session.unwatched_since + UNWATCHED_TRIM_MS
}

pub fn trim_ring(session: &mut Session) {
    while session.ring.len() > 1 {
        if let Some(dropped) = session.ring.pop_front() {
            session.ring_bytes -= dropped.len();
            session.ring_start += dropped.len() as u64;
        }
    }
}
