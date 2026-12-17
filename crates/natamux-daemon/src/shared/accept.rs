//! What an accept loop does after `accept` fails.

use std::io;
use std::time::Duration;

/// A failed accept (no free file handle, a client that left at once) says nothing about the
/// listener, so the loop logs it, waits this long and goes on. The wait keeps a full handle table
/// from turning the loop into a busy spin.
const PAUSE: Duration = Duration::from_millis(50);

/// Logs the error and returns how long to sleep before the next `accept`.
pub fn after_accept_error(error: &io::Error) -> Duration {
    eprintln!("A connection could not be accepted: {error}");
    PAUSE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_handle_table_and_an_aborted_connection_are_waited_out() {
        // 24 is EMFILE on Linux and macOS; Windows has no such code, so a raw 24 is any error.
        let emfile = io::Error::from_raw_os_error(24);
        let aborted = io::Error::from(io::ErrorKind::ConnectionAborted);
        assert_eq!(after_accept_error(&emfile), Duration::from_millis(50));
        assert_eq!(after_accept_error(&aborted), Duration::from_millis(50));
    }
}
