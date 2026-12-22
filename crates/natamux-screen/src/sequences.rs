//! Escape sequences in the raw output of a shell, also when one is cut between two reads.

use std::borrow::Cow;

use memchr::memmem;

const ESC: u8 = 0x1b;

/// What `clear` prints on macOS: it clears the history, then the screen.
const CLEAR: &[u8] = b"\x1b[3J\x1b[H\x1b[2J";
/// The same with the history last, as `clear` prints it on Linux.
const CLEAR_HISTORY_LAST: &[u8] = b"\x1b[H\x1b[2J\x1b[3J";

/// alacritty moves the screen into the history when a program erases it, so after the `clear` of
/// macOS the last screen was still there to scroll back to. xterm erases it in place. The length
/// stays, so do the offsets of the output.
///
/// shortcut: a `clear` cut between two reads keeps its order; it prints all of it in one write.
pub fn clear_history_last(output: Cow<'_, [u8]>) -> Cow<'_, [u8]> {
    let found: Vec<usize> = memmem::find_iter(&output, CLEAR).collect();
    if found.is_empty() {
        return output;
    }
    let mut output = output.into_owned();
    for at in found {
        output[at..at + CLEAR.len()].copy_from_slice(CLEAR_HISTORY_LAST);
    }
    Cow::Owned(output)
}

/// The most kept of a cut sequence. Only a string such as a title or a clipboard text gets this
/// long, and a terminal that gets its start takes the rest as part of the string.
const MAX_CUT: usize = 4096;

/// The start of the escape sequence that the output so far stopped inside of.
#[derive(Default)]
pub(crate) struct CutSequence {
    start: Vec<u8>,
}

impl CutSequence {
    /// Empty when the output ended outside a sequence.
    pub(crate) fn start(&self) -> &[u8] {
        &self.start
    }

    // ESC ends the sequence before it, so only the last one can be cut.
    pub(crate) fn scan(&mut self, data: &[u8]) {
        let rest = match memchr::memrchr(ESC, data) {
            Some(at) => {
                self.start.clear();
                &data[at..]
            }
            None if self.start.is_empty() => return,
            None => data,
        };
        if goes_on(self.start.iter().chain(rest).copied()) {
            let room = MAX_CUT.saturating_sub(self.start.len());
            self.start.extend_from_slice(&rest[..rest.len().min(room)]);
        } else {
            self.start.clear();
        }
    }
}

/// Whether a sequence that starts with ESC has not ended yet, by the rules of the vte parser.
fn goes_on(sequence: impl Iterator<Item = u8>) -> bool {
    let mut rest = sequence.skip(1);
    match rest.next() {
        None => true,
        Some(b'[') => rest.all(|byte| (0x20..=0x3f).contains(&byte)),
        // A character set: one more byte ends it.
        Some(0x20..=0x2f) => rest.all(|byte| (0x20..=0x2f).contains(&byte)),
        // Strings: BEL ends an OSC, CAN and SUB end each of them. ESC does too, see `scan`.
        Some(b']') => rest.all(|byte| !matches!(byte, 0x07 | 0x18 | 0x1a)),
        Some(b'P') => rest.all(|byte| !matches!(byte, 0x18 | 0x1a | 0x9c)),
        Some(b'X' | b'^' | b'_') => rest.all(|byte| !matches!(byte, 0x18 | 0x1a)),
        Some(_) => false,
    }
}

const BEGIN_SYNC: &[u8] = b"\x1b[?2026h";
const END_SYNC: &[u8] = b"\x1b[?2026l";

/// Follows the begin and end of synchronized frames, also when a sequence is cut between reads.
#[derive(Default)]
pub(crate) struct SyncFrame {
    pub(crate) open: bool,
    tail: Vec<u8>,
}

impl SyncFrame {
    // Every marker starts with ESC, which plain output rarely has: only those places are looked at.
    pub(crate) fn scan(&mut self, data: &[u8]) {
        let marker_at = |bytes: &[u8], at: usize| {
            let rest = &bytes[at..];
            if rest.starts_with(BEGIN_SYNC) {
                Some(true)
            } else if rest.starts_with(END_SYNC) {
                Some(false)
            } else {
                None
            }
        };
        let last = memchr::memrchr_iter(0x1b, data).find_map(|at| marker_at(data, at));
        let keep = BEGIN_SYNC.len() - 1;
        let found = last.or_else(|| {
            // A marker cut between two writes starts in the tail.
            let mut joined = self.tail.clone();
            let tail_len = joined.len();
            joined.extend_from_slice(&data[..data.len().min(keep)]);
            (0..tail_len).rev().find_map(|at| marker_at(&joined, at))
        });
        if let Some(open) = found {
            self.open = open;
        }
        let mut tail = std::mem::take(&mut self.tail);
        tail.extend_from_slice(&data[data.len().saturating_sub(keep)..]);
        self.tail = tail.split_off(tail.len().saturating_sub(keep));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Screen;

    /// The start kept after these writes.
    fn cut(writes: &[&[u8]]) -> Vec<u8> {
        let mut cut = CutSequence::default();
        for write in writes {
            cut.scan(write);
        }
        cut.start().to_vec()
    }

    #[test]
    fn keeps_the_start_of_a_cut_sequence() {
        let cases: [(&[&[u8]], &[u8]); 14] = [
            (&[b"row\x1b"], b"\x1b"),
            (&[b"row\x1b["], b"\x1b["),
            (&[b"\x1b[31mrow\x1b[", b"38;5"], b"\x1b[38;5"),
            (&[b"row\x1b[", b"7G124"], b""),
            (&[b"\x1b", b"[7Grow"], b""),
            (&[b"\x1b[1\x1b[2"], b"\x1b[2"),
            (&[b"\x1b(", b"B"], b""),
            (&[b"\x1b("], b"\x1b("),
            (&[b"\x1b]0;ti", b"tle"], b"\x1b]0;title"),
            (&[b"\x1b]0;ti", b"tle\x07row"], b""),
            (&[b"\x1b]0;title\x1b", b"\\row"], b""),
            (&[b"\x1bPq", b"data"], b"\x1bPqdata"),
            (&[b"\x1b7row"], b""),
            (&[b"plain", b" text"], b""),
        ];
        for (writes, start) in cases {
            assert_eq!(cut(writes), start, "{writes:?}");
        }
    }

    #[test]
    fn a_long_string_keeps_its_first_bytes_and_still_ends() {
        let long = [b'x'; MAX_CUT];
        assert_eq!(cut(&[b"\x1b]52;c;", &long, &long]).len(), MAX_CUT);
        assert_eq!(cut(&[b"\x1b]52;c;", &long, &long, b"\x07"]), b"");
    }

    // Regression (T-0515 M101): a snapshot cut inside `ESC [ 7 G` left its start out, and the
    // pane showed the rest as text: "row7G124".
    #[test]
    fn a_snapshot_goes_on_inside_a_cut_sequence() {
        let output = b"\x1b]0;title\x07row\x1b[7G124\x1b[11G\x1b[1mSheep\x1b(B";
        for at in 0..=output.len() {
            let (before, after) = output.split_at(at);
            let mut screen = Screen::new(40, 4);
            screen.write(before);
            let mut pane = Screen::new(40, 4);
            pane.write(&screen.snapshot());
            pane.write(after);
            assert_eq!(pane.last_lines(4), "row   124 Sheep", "cut at {at}");
        }
    }

    #[test]
    fn a_saved_screen_has_no_cut_sequence() {
        let mut screen = Screen::new(40, 4);
        screen.write(b"row\x1b[");
        assert_eq!(screen.snapshot_tail(10), b"row");
    }

    // Regression (T-0515 M301): the last screen stayed in the history after `clear` on macOS.
    #[test]
    fn nothing_is_left_above_the_screen_after_the_clear_of_macos() {
        let mut output: Vec<u8> = (1..=60)
            .flat_map(|row| format!("old {row}\r\n").into_bytes())
            .collect();
        output.extend_from_slice(b"\x1b[3J\x1b[H\x1b[2J$ ");
        let mut screen = Screen::new(40, 24);
        screen.write(&clear_history_last(Cow::Borrowed(&output)));
        assert_eq!(screen.last_lines(usize::MAX), "$");
    }

    #[test]
    fn only_a_clear_changes_the_output() {
        let plain = b"\x1b[2J\x1b[3J\x1b[H\x1b[H\x1b[2J";
        let same = clear_history_last(Cow::Borrowed(plain));
        assert!(matches!(same, Cow::Borrowed(_)));
        let twice = [CLEAR, b"a", CLEAR].concat();
        assert_eq!(
            clear_history_last(Cow::Borrowed(&twice)).into_owned(),
            [CLEAR_HISTORY_LAST, b"a", CLEAR_HISTORY_LAST].concat()
        );
    }
}
