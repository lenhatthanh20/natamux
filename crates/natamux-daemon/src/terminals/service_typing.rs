//! Typing into a shell for the daemon itself: a command line of a stage or an agent, a prompt.

use natamux_proto::terminals::text::plain_text;

use super::service::TerminalService;
use super::session_input::{submit, write};
use super::shells::lock;
use super::types::{Size, TerminalError};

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
}
