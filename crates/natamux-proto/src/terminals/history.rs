//! How much history a terminal keeps above its screen (`scrollbackLines`): in the app, and in the
//! screen the daemon keeps for each shell. Like Ghostty, the limit is memory, not lines: a wide
//! terminal keeps fewer rows.

pub const TERMINAL_HISTORY_BYTES: usize = 10_000_000;
/// The size of an `alacritty_terminal` cell on 64-bit (the screen crate asserts it).
pub const BYTES_PER_CELL: usize = 24;
pub const TERMINAL_SCROLLBACK_MIN_LINES: usize = 1000;
pub const TERMINAL_SCROLLBACK_MAX_LINES: usize = 10_000;
/// History rows in the screen the daemon saves to disk for a restart. A catch-up snapshot had
/// this limit too (T-0221 P8), but the app swaps in a new screen built from the snapshot, so a
/// terminal that fell behind lost its older rows: every snapshot is the full history now (T-0403).
pub const CATCH_UP_HISTORY_ROWS: usize = 1000;
/// History rows the daemon's screen keeps as cells. Older rows are kept as the bytes a snapshot
/// writes for them, about a twentieth of the memory (T-0438 C-T1).
pub const DAEMON_HOT_HISTORY_ROWS: usize = 1000;
// Every terminal keeps at least the hot rows, so the cold rows are always the oldest ones.
const _: () = assert!(DAEMON_HOT_HISTORY_ROWS <= TERMINAL_SCROLLBACK_MIN_LINES);

/// The rows a terminal of this width keeps above its screen.
pub fn scrollback_lines(cols: u16) -> usize {
    let fit = TERMINAL_HISTORY_BYTES / (usize::from(cols.max(1)) * BYTES_PER_CELL);
    fit.clamp(TERMINAL_SCROLLBACK_MIN_LINES, TERMINAL_SCROLLBACK_MAX_LINES)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_terminal_keeps_fewer_rows_within_the_limits() {
        assert_eq!(scrollback_lines(1), TERMINAL_SCROLLBACK_MAX_LINES);
        assert_eq!(scrollback_lines(80), 5208);
        assert_eq!(scrollback_lines(200), 2083);
        assert_eq!(scrollback_lines(1000), TERMINAL_SCROLLBACK_MIN_LINES);
        assert_eq!(scrollback_lines(0), TERMINAL_SCROLLBACK_MAX_LINES);
    }
}
