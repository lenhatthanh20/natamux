//! The find of a remote terminal: a background scan, and the matches the screen shows.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use gpui::{App, Task};

use super::RemoteTerminal;
use super::screen::{Range, Search};
use crate::terminals::term::model::find_scan::Found;

impl RemoteTerminal {
    /// Searches the shown screen for `pattern`, on a background task: at most `MAX_MATCHES`.
    /// None when the pattern is not a valid search.
    pub fn find(&self, pattern: &str, cx: &mut App) -> Option<Task<Vec<Range>>> {
        let scan = self.find_until(pattern, Arc::new(AtomicBool::new(false)), cx)?;
        let matches = async move { scan.await.map(|found| found.matches).unwrap_or_default() };
        Some(cx.background_executor().spawn(matches))
    }

    /// The same, stopped when `cancel` is set: the task gives None then.
    pub fn find_until(
        &self,
        pattern: &str,
        cancel: Arc<AtomicBool>,
        cx: &mut App,
    ) -> Option<Task<Option<Found>>> {
        let search = Search::new(pattern)?;
        Some(
            self.terminal
                .update(cx, |terminal, cx| terminal.find_matches(search, cancel, cx)),
        )
    }

    /// Shows the matches of a find, the first one active. With none, the match selected before
    /// goes too: it is no hit of this find.
    pub fn set_matches(&self, matches: Vec<Range>, cx: &mut App) {
        self.terminal.update(cx, |terminal, cx| {
            let found = !matches.is_empty();
            terminal.matches = matches;
            if found {
                terminal.activate_match(0);
            } else {
                terminal.deselect_match();
            }
            cx.notify();
        });
    }

    /// Shows the matches of a new scan and keeps the selection where it is.
    pub fn replace_matches(&self, matches: Vec<Range>, cx: &mut App) {
        self.terminal.update(cx, |terminal, cx| {
            terminal.matches = matches;
            cx.notify();
        });
    }

    /// Selects match `index` and scrolls it into view.
    pub fn activate_match(&self, index: usize, cx: &mut App) {
        self.terminal.update(cx, |terminal, cx| {
            terminal.activate_match(index);
            cx.notify();
        });
    }

    pub fn clear_matches(&self, cx: &mut App) {
        self.terminal.update(cx, |terminal, cx| {
            terminal.matches.clear();
            cx.notify();
        });
    }

    #[cfg(test)]
    pub fn match_count(&self, cx: &App) -> usize {
        self.terminal.read(cx).matches.len()
    }
}
