//! The phone hold (T-0496): while the phone page shows a shell, the shell takes the phone's size,
//! so a full-screen agent draws its own screen for the phone. As in Orca and herdr, the client in
//! use decides the size; the page never reflows a desktop-size screen.
//!
//! The phone size is never the claimed size: a new shell still starts at the desktop's size.

use std::sync::Arc;

use super::session_input::set_size;
use super::types::{PhoneHold, Session, Size};

/// A hold ends this long after the last phone read with a size. The page reads every 3 s while
/// it is visible, so a hidden page, a locked phone or another terminal ends it.
pub const PHONE_HOLD_MS: u64 = 15_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldEnd {
    Timeout,
    /// A desktop client claimed the size.
    Mac,
    Closed,
}

impl HoldEnd {
    fn name(self) -> &'static str {
        match self {
            HoldEnd::Timeout => "timeout",
            HoldEnd::Mac => "mac",
            HoldEnd::Closed => "closed",
        }
    }
}

/// A phone read at `size`. It starts or renews the hold, unless the Mac took the size back
/// during this visit and the page did not ask again (`fit`).
pub fn phone_read(session: &mut Session, size: Size, fit: bool) {
    let now = session.now();
    let new_visit = session
        .phone
        .read_at
        .is_none_or(|at| now.saturating_sub(at) >= PHONE_HOLD_MS);
    session.phone.read_at = Some(now);
    if session.phone.taken && !fit && !new_visit {
        return;
    }
    session.phone.taken = false;
    let scheduler = Arc::clone(&session.scheduler);
    let (before, from) = match session.phone.hold.take() {
        Some(mut old) => {
            scheduler.clear(&mut old.timer);
            (old.before, old.size)
        }
        None => (session.size, session.size),
    };
    if from != size || session.size != size {
        eprintln!(
            "{}",
            hold_line(&session.task_id, &session.terminal, from, size)
        );
    }
    let timer = session.later(PHONE_HOLD_MS, |session| {
        end_hold(session, HoldEnd::Timeout);
    });
    session.phone.hold = Some(PhoneHold {
        size,
        before,
        timer: Some(timer),
    });
    set_size(session, size);
}

/// Ends the hold, if one is on. A timeout gives the size to the desktop client that claimed it
/// last (the rule of `Detach::detach`), else the size from before the hold. `Mac`: the caller
/// sets that client's size, and the phone does not hold again in this visit.
pub fn end_hold(session: &mut Session, end: HoldEnd) {
    let Some(mut hold) = session.phone.hold.take() else {
        return;
    };
    Arc::clone(&session.scheduler).clear(&mut hold.timer);
    eprintln!("{}", ended_line(&session.task_id, &session.terminal, end));
    match end {
        HoldEnd::Timeout => {
            let size = last_claimed(session).unwrap_or(hold.before);
            set_size(session, size);
        }
        HoldEnd::Mac => session.phone.taken = true,
        HoldEnd::Closed => {}
    }
}

/// Whether the phone holds the size now: a desktop client that leaves then gives no size.
pub fn holds(session: &Session) -> bool {
    session.phone.hold.is_some()
}

fn last_claimed(session: &Session) -> Option<Size> {
    session
        .clients
        .iter()
        .rev()
        .find(|(_, state)| state.claimed)
        .map(|(_, state)| state.size)
}

fn hold_line(task_id: &str, terminal: &str, from: Size, to: Size) -> String {
    format!(
        "terminal {task_id}/{terminal}: phone hold {}x{} -> {}x{}",
        from.cols, from.rows, to.cols, to.rows
    )
}

fn ended_line(task_id: &str, terminal: &str, end: HoldEnd) -> String {
    format!(
        "terminal {task_id}/{terminal}: phone hold ended ({})",
        end.name()
    )
}

#[cfg(test)]
#[path = "service_phone_tests.rs"]
mod tests;
