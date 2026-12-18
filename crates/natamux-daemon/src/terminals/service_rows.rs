//! The screen of a shell for a client that draws the rows itself (the phone page, T-0485).

use natamux_screen::Run;

use super::service::TerminalService;
use super::shells::lock;

pub struct ScreenRows {
    /// Changes when the screen may have changed: the shell, its output so far and its size.
    pub rev: String,
    /// None: the caller has this `rev`, so no row was read.
    pub lines: Option<Vec<Vec<Run>>>,
}

impl TerminalService {
    /// The last rows of a shell with their styles, or only the `rev` when it is `have`. None
    /// when the shell is not open.
    pub fn screen_rows(
        &self,
        task_id: &str,
        terminal: &str,
        max_rows: usize,
        have: Option<&str>,
    ) -> Option<ScreenRows> {
        let session = self.inner.get(task_id, terminal)?;
        let guard = lock(&session);
        let (cols, rows) = guard.screen.size();
        // The screen parses output at once; the offset moves when the batch is sent.
        let output = guard.offset + guard.batch.len() as u64;
        let rev = format!("{}.{output}.{cols}x{rows}", guard.shell_id);
        let lines = (have != Some(rev.as_str())).then(|| guard.screen.last_rows(max_rows));
        Some(ScreenRows { rev, lines })
    }
}
