//! Typing into a shell for the daemon itself: a command line of a stage or an agent, a prompt.

use natamux_proto::terminals::text::plain_text;

use super::service::TerminalService;
use super::session_input::{submit, write};
use super::shells::lock;
use super::types::{Size, TerminalError};
/// Quiet time after output that means the program's screen is ready (as `pasted_prompt`).
pub const SETTLE_MS: u64 = 1_500;
/// How long after a shell starts its agent may still be loading: keys typed then can be lost.
pub const AGENT_START_MS: u64 = 10_000;
pub const READY_LATEST_MS: u64 = 30_000;

impl TerminalService {
    /// Types a command line into a shell of the task, starting the shell first when needed. A
    /// new shell starts at the size a client claimed last, and at `size` before any claim: a
    /// program such as Claude Code draws again at every new width, so the size the next viewer
    /// most likely has saves a resize (T-0403).
    pub fn run(
        &self,
        task_id: &str,
        line: &str,
        terminal: &str,
        size: Size,
    ) -> Result<(), TerminalError> {
        let size = lock(&self.inner.claimed_size).unwrap_or(size);
        let (session, _) = self.inner.ensure(task_id, terminal, size)?;
        write(&mut lock(&session), &format!("{line}\r"));
        Ok(())
    }

    /// Pastes text into a shell and presses Enter, so the agent there takes it as its next
    /// prompt. Bracketed paste keeps line breaks from sending the text early. The text loses
    /// escapes and control bytes: one could end the paste early.
    pub fn paste(&self, task_id: &str, text: &str, terminal: &str) -> Result<(), TerminalError> {
        let session = self
            .inner
            .get(task_id, terminal)
            .ok_or_else(|| TerminalError::NoTerminal(task_id.into()))?;
        let mut guard = lock(&session);
        write(
            &mut guard,
            &format!("\x1b[200~{}\x1b[201~", plain_text(text)),
        );
        submit(&mut guard);
        Ok(())
    }

    /// Whether the owner typed in the shell in the last `ms`. Only a client `input` counts.
    pub fn typed_within(&self, task_id: &str, terminal: &str, ms: u64) -> bool {
        self.last_typed_at(task_id, terminal)
            .is_some_and(|at| self.inner.now() < at.saturating_add(ms))
    }

    /// The owner's last key in the shell, None when never typed or the shell is gone.
    pub fn last_typed_at(&self, task_id: &str, terminal: &str) -> Option<u64> {
        let session = self.inner.get(task_id, terminal)?;
        lock(&session).last_typed_at
    }

    /// Notes whether the agent may have put the prompt of a stopped turn back into its input box.
    /// The owner's keys do not show that text. Its length is not known, so Backspace does not
    /// end it: only a key that empties the line, or the next prompt.
    pub fn note_text_back(&self, task_id: &str, terminal: &str, back: bool) {
        if let Some(session) = self.inner.get(task_id, terminal) {
            lock(&session).text_back = back;
        }
    }

    /// Whether the line holds text that was not sent: the owner's, or a stopped prompt.
    pub fn has_draft(&self, task_id: &str, terminal: &str) -> bool {
        let Some(session) = self.inner.get(task_id, terminal) else {
            return false;
        };
        let guard = lock(&session);
        guard.draft_chars > 0 || guard.text_back
    }

    /// Whether the owner pressed Enter in the shell at `at` or later. Not `last_typed_at`: focus
    /// reports and the terminal's own replies count there, and a CLI asks for those as it loads.
    pub fn entered_since(&self, task_id: &str, terminal: &str, at: u64) -> bool {
        let session = self.inner.get(task_id, terminal);
        session.is_some_and(|session| lock(&session).last_enter_at >= Some(at))
    }

    /// When the program in the shell counts as ready for typed text: `AGENT_START_MS` after the
    /// shell started and `SETTLE_MS` after its last output, but no later than `READY_LATEST_MS`
    /// after the start (a status line may redraw for ever). None when it is ready now, or the
    /// shell is gone.
    pub fn ready_at(&self, task_id: &str, terminal: &str) -> Option<u64> {
        let session = self.inner.get(task_id, terminal)?;
        let guard = lock(&session);
        let started = guard.started_at;
        let quiet_at = guard
            .last_output_at
            .map_or(0, |at| at.saturating_add(SETTLE_MS));
        let quiet_at = quiet_at.min(started.saturating_add(READY_LATEST_MS));
        let at = quiet_at.max(started.saturating_add(AGENT_START_MS));
        (at > guard.now()).then_some(at)
    }
}

/// What the owner's keys did to their unsent line.
#[derive(Clone, Copy, Debug, Default)]
pub struct Typed {
    /// How many characters the line holds now, a guess.
    pub chars: usize,
    /// Enter was one of the keys.
    pub entered: bool,
    /// One of the keys emptied the line.
    pub emptied: bool,
}

/// The unsent line of `chars` characters after the keys in `data`. Enter, Ctrl-C and Ctrl-U empty
/// it, Backspace takes one, escape sequences (arrows, focus and mouse reports) change nothing,
/// other text adds. Line breaks inside a bracketed paste are text.
pub fn typed(chars: usize, data: &str) -> Typed {
    let mut line = Typed {
        chars,
        ..Typed::default()
    };
    let mut keys = data.chars();
    let mut in_paste = false;
    while let Some(key) = keys.next() {
        match key {
            '\x1b' => match escape(&mut keys).as_str() {
                "[200~" => in_paste = true,
                "[201~" => in_paste = false,
                _ => {}
            },
            '\r' | '\n' if in_paste => line.chars += 1,
            '\r' | '\n' => (line.chars, line.entered, line.emptied) = (0, true, true),
            '\x03' | '\x15' => (line.chars, line.emptied) = (0, true),
            '\x7f' | '\x08' => line.chars = line.chars.saturating_sub(1),
            key if key.is_control() => {}
            _ => line.chars += 1,
        }
    }
    line
}

/// Takes the rest of an escape sequence after ESC: CSI up to its final byte, SS3 and Alt with
/// one more character, OSC, DCS, SOS, PM and APC strings up to ST or BEL. The app sends its
/// terminal replies (colour answers) as input too. A lone ESC takes nothing.
fn escape(keys: &mut std::str::Chars<'_>) -> String {
    let mut sequence = String::new();
    match keys.next() {
        Some('[') => {
            sequence.push('[');
            for key in keys.by_ref() {
                sequence.push(key);
                if ('\x40'..='\x7e').contains(&key) {
                    break;
                }
            }
        }
        Some(kind @ (']' | 'P' | 'X' | '^' | '_')) => {
            sequence.push(kind);
            while let Some(key) = keys.next() {
                if key == '\x07' {
                    break;
                }
                if key == '\x1b' {
                    keys.next();
                    break;
                }
                sequence.push(key);
            }
        }
        Some('O') => {
            sequence.push('O');
            sequence.extend(keys.next());
        }
        Some(key) => sequence.push(key),
        None => {}
    }
    sequence
}

#[cfg(test)]
mod tests {
    use super::typed;

    fn draft_after(chars: usize, data: &str) -> usize {
        typed(chars, data).chars
    }

    /// T-0510 M6: a notice must not be typed onto the owner's unsent text.
    #[test]
    fn draft_follows_the_owner_keys() {
        assert_eq!(draft_after(0, "kkk"), 3);
        assert_eq!(draft_after(3, "\r"), 0);
        assert_eq!(draft_after(3, "ab\r"), 0);
        assert_eq!(draft_after(0, "ab\rc"), 1);
        assert_eq!(draft_after(2, "\x7f\x7f\x7f"), 0);
        assert_eq!(draft_after(4, "\x03"), 0);
        assert_eq!(draft_after(4, "\x15"), 0);
        // Arrows, a focus report and an SGR mouse report.
        assert_eq!(draft_after(0, "\x1b[A\x1bOB\x1b[I\x1b[<0;10;5M"), 0);
        assert_eq!(draft_after(0, "\x1b[200~a\nb\x1b[201~"), 3);
        assert_eq!(draft_after(1, "\x1b"), 1);
        assert_eq!(draft_after(0, "đã"), 2);
    }

    #[test]
    fn enter_counts_only_as_a_key_of_its_own() {
        for data in ["\r", "ab\r", "ab\rc", "\x1b[A\r"] {
            assert!(typed(0, data).entered, "{data:?}");
        }
        // Alt-Enter and a line break in a paste add a line to the text.
        for data in ["ab", "\x03", "\x1b\r", "\x1b[200~a\rb\x1b[201~", "\x1b[I"] {
            assert!(!typed(2, data).entered, "{data:?}");
        }
    }

    /// Terminal replies come through client input and are not the owner's text.
    #[test]
    fn terminal_replies_are_not_draft() {
        assert_eq!(draft_after(0, "\x1b]11;rgb:1e1e/1e1e/1e1e\x1b\\"), 0);
        assert_eq!(draft_after(0, "\x1b]10;rgb:ffff/ffff/ffff\x07"), 0);
        assert_eq!(draft_after(0, "\x1bP1$r0m\x1b\\"), 0);
        assert_eq!(draft_after(0, "\x1b_Gi=1;OK\x1b\\ab"), 2);
    }
}
