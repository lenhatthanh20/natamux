//! The numbers of `terminal-limits.ts`, in milliseconds and bytes. `tests/limits.rs` checks them
//! against the TypeScript.

pub use natamux_proto::terminals::list::SHELL_PROGRAMS;
pub use natamux_proto::terminals::messages::MAIN_TERMINAL;
pub use natamux_pty::input_gap::{ENTER_AFTER_PASTE_MS, INPUT_GAP_MS};

/// Hundreds of shells at once (T-0438). The daemon raises its open file limit at start, and a
/// shell holds one pty fd.
pub const MAX_SESSIONS: usize = 512;
/// One task cannot take every slot.
pub const MAX_SESSIONS_PER_TASK: usize = 64;
pub const TICKET_TTL_MS: u64 = 30_000;
/// Open (not yet used or expired) socket tickets.
pub const MAX_OPEN_TICKETS: usize = 256;
/// Output is sent in batches. A chunk that comes after a quiet moment and is small (typing echo)
/// goes out at once; anything else waits this long for more.
pub const OUTPUT_COALESCE_MS: u64 = 4;
pub const OUTPUT_IDLE_BYTES: usize = 1024;
/// A shell answers a key in a few writes, a ms or two apart; 40 ms is longer than that and
/// shorter than a keystroke gap of a fast typist.
pub const ECHO_WINDOW_MS: u64 = 40;
/// Within ECHO_WINDOW_MS of input, pending output under this goes out at once: an echo, not a flood.
pub const ECHO_SMALL_BYTES: usize = 256;
/// Shells parse in `parse_lanes` lanes. A read is parsed in turns of at most this much, so a
/// flood in one shell does not hold the others for a whole 64 KiB read.
pub const PARSE_TURN_BYTES: usize = 16 * 1024;
/// No frame is larger, so a big snapshot or a flood never makes one huge message.
pub const OUTPUT_FRAME_BYTES: usize = 64 * 1024;
/// The last output sent, kept for a client that comes back and only needs what it missed. 2 MiB,
/// so a terminal hidden for a short task switch resumes from the ring and draws in place.
pub const OUTPUT_RING_BYTES: usize = 2 * 1024 * 1024;
/// A shell with no client this long drops its ring but the last frame.
pub const UNWATCHED_TRIM_MS: u64 = 60_000;
/// A snapshot waits at most this long for a program to finish drawing a frame (mode 2026).
pub const SNAPSHOT_SYNC_WAIT_MS: u64 = 150;
/// A client with more output not acked than this is behind: its live output is dropped.
pub const CLIENT_HIGH_WATER: u64 = 512 * 1024;
/// A hidden client gets at most this much live output per window, counted from when it hid.
pub const HIDDEN_BUDGET_BYTES: u64 = 256 * 1024;
pub const HIDDEN_BUDGET_WINDOW_MS: u64 = 1000;
/// A behind client is caught up once the shell wrote less than cols * rows / 8 bytes in the last
/// RESYNC_QUIET_WINDOW_MS, or once it has been behind RESYNC_MAX_WAIT_MS. It gets at most one
/// snapshot per RESYNC_MAX_WAIT_MS.
pub const RESYNC_QUIET_WINDOW_MS: u64 = 100;
pub const RESYNC_MAX_WAIT_MS: u64 = 2000;
/// A behind client whose acks made no progress for this long, while the shell is quiet, gets a
/// snapshot anyway: a stuck tab or a client bug must not freeze its screen for good.
pub const ACK_STALL_MS: u64 = 5000;
/// A shell gets this long to end after SIGHUP, then it is killed.
pub const KILL_GRACE_MS: u64 = 2000;
/// How long a killed shell may take to end before a close stops waiting.
pub const EXIT_WAIT_MS: u64 = 1000;
/// A shell of a done or cancelled task that nobody looks at ends after this long, unless a
/// program runs in it.
pub const ENDED_IDLE_MS: u64 = 60_000;
/// The shells of a task that printed nothing for about this long went quiet.
pub const WORKSPACE_QUIET_MS: u64 = 500;
/// `ENDED_SHELL_LINES`: the last lines of each shell that a finished task keeps.
pub const ENDED_SHELL_LINES: usize = 200;

/// How many shells parse at the same time: half the cores, 2 to 4. Floods in many shells take at
/// most 4 cores. On 1 or 2 cores the 2 lanes can take every core: one lane makes a typed shell wait
/// behind every flooding one again, and a turn is short (PARSE_TURN_BYTES), so the OS still runs
/// the dashboards between turns.
pub fn parse_lanes() -> usize {
    lanes_for(std::thread::available_parallelism().map_or(1, usize::from))
}

fn lanes_for(cores: usize) -> usize {
    (cores / 2).clamp(2, 4)
}

#[cfg(test)]
mod tests {
    use super::lanes_for;

    #[test]
    fn parse_lanes_are_2_to_4_for_any_core_count() {
        let lanes: Vec<usize> = [1, 2, 4, 6, 8, 10, 16, 64].map(lanes_for).to_vec();
        assert_eq!(lanes, [2, 2, 2, 3, 4, 4, 4, 4]);
    }
}
