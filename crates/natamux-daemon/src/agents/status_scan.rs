//! Finds the reports of the Program Status Protocol (`ESC ] 7501 ; name=value : … ST`) in the
//! output of a terminal, and the question a program asks before it sends them
//! (`ESC ] 7501 ; ? ST`). Only what Natamux uses is read; a report it does not know changes
//! nothing.

const BELL: u8 = 0x07;
const ESC: u8 = 0x1b;
/// CAN and SUB break a sequence off.
const CAN: u8 = 0x18;
const SUB: u8 = 0x1a;

const PREFIX: &[u8] = b"7501;";
/// The longest report the protocol allows.
const MAX_BODY: usize = 4096;

/// The states that are no sign of an agent at its prompt.
const OTHER_STATES: [&str; 5] = ["working", "done", "blocked", "error", "clear"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Said {
    /// The program asks whether the terminal reads its reports.
    Asks,
    Idle,
    /// Any other state of the protocol.
    Other,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum At {
    #[default]
    Text,
    Escape,
    Osc,
    OscEscape,
}

/// Where the output of a terminal stands. Kept across chunks: a sequence can come in two.
#[derive(Debug, Default)]
pub(super) struct StatusScan {
    at: At,
    /// The OSC sequence so far, at most one byte longer than a report may be.
    body: Vec<u8>,
}

impl StatusScan {
    pub(super) fn read(&mut self, data: &[u8], mut said: impl FnMut(Said)) {
        if self.at == At::Text && !data.contains(&ESC) {
            return;
        }
        for &byte in data {
            self.at = match (self.at, byte) {
                (At::Osc, BELL) | (At::OscEscape, b'\\') => {
                    if let Some(found) = said_in(&self.body) {
                        said(found);
                    }
                    At::Text
                }
                (At::Osc, ESC) => At::OscEscape,
                (At::Osc, CAN | SUB) => At::Text,
                (At::Osc, _) => {
                    if self.body.len() <= MAX_BODY {
                        self.body.push(byte);
                    }
                    At::Osc
                }
                (At::Escape | At::OscEscape, b']') => {
                    self.body.clear();
                    At::Osc
                }
                (_, ESC) => At::Escape,
                _ => At::Text,
            };
        }
    }
}

/// What the body of an OSC sequence says, if it is a report about the program as a whole. One with
/// an `id` is about a part of its work.
fn said_in(body: &[u8]) -> Option<Said> {
    if body.len() > MAX_BODY {
        return None;
    }
    let text = std::str::from_utf8(body.strip_prefix(PREFIX)?).ok()?;
    if text == "?" {
        return Some(Said::Asks);
    }
    let mut state = None;
    for (name, value) in text.split(':').filter_map(|pair| pair.split_once('=')) {
        match name {
            "id" => return None,
            // The last one counts.
            "state" => state = Some(value),
            _ => {}
        }
    }
    match state? {
        "idle" => Some(Said::Idle),
        other => OTHER_STATES.contains(&other).then_some(Said::Other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(chunks: &[&[u8]]) -> Vec<Said> {
        let mut scan = StatusScan::default();
        let mut found = Vec::new();
        for chunk in chunks {
            scan.read(chunk, |said| found.push(said));
        }
        found
    }

    // The bytes around the question in a recorded start of Claude Code
    // (natamux-screen/tests/fixtures/t0446/a/0-start.bin).
    #[test]
    fn finds_the_question_of_claude_code() {
        let start = b"\x1b[>0q\x1b[?u\x1b]7501;?\x07\x1b[c\x1b]0;\xe2\x9c\xb3 Claude Code\x07";
        assert_eq!(said(&[start]), [Said::Asks]);
        for cut in 1..start.len() {
            let (first, rest) = start.split_at(cut);
            assert_eq!(said(&[first, rest]), [Said::Asks], "cut at {cut}");
        }
    }

    #[test]
    fn reads_the_state_of_a_report() {
        for (report, found) in [
            ("state=idle", Some(Said::Idle)),
            ("app=claude:state=idle:title=Q2xhdWRl", Some(Said::Idle)),
            ("state=working:progress=40", Some(Said::Other)),
            ("state=blocked:kind=permission", Some(Said::Other)),
            ("state=working:state=idle", Some(Said::Idle)),
            // Not for Natamux, or not known: nothing changes.
            ("state=idle:id=agent/1", None),
            ("state=IDLE", None),
            ("state=sleeping", None),
            ("state=", None),
            ("app=claude", None),
            ("idle", None),
            ("", None),
            ("?:states=idle", None),
        ] {
            let found = Vec::from_iter(found);
            let bell = format!("a\x1b]7501;{report}\x07b");
            assert_eq!(said(&[bell.as_bytes()]), found, "{report}");
            let string_end = format!("a\x1b]7501;{report}\x1b\\b");
            assert_eq!(said(&[string_end.as_bytes()]), found, "{report}");
        }
    }

    #[test]
    fn other_sequences_and_plain_text_say_nothing() {
        for text in [
            "7501;state=idle\x07",
            "\x1b]0;7501;state=idle\x07",
            "\x1b]75010;state=idle\x07",
            "\x1b[7501;state=idle\x07",
            "\x1b]7501;state=idle",
            "\x1b]7501;state=idle\x18\x07",
            "\x1b]7501;state=idle\x1b[0m\x07",
        ] {
            assert!(said(&[text.as_bytes()]).is_empty(), "{text:?}");
        }
        assert!(said(&[b"\x1b]7501;state=\xff\xfe:state=idle\x07"]).is_empty());
    }

    #[test]
    fn a_report_that_is_too_long_is_dropped_and_the_next_one_is_read() {
        let long = format!("\x1b]7501;state=idle:msg={}\x07", "A".repeat(2 * MAX_BODY));
        let mut scan = StatusScan::default();
        scan.read(long.as_bytes(), |said| panic!("{said:?}"));
        assert!(scan.body.len() <= MAX_BODY + 1);
        let mut found = Vec::new();
        scan.read(b"\x1b]7501;state=idle\x07", |said| found.push(said));
        assert_eq!(found, [Said::Idle]);
    }
}
