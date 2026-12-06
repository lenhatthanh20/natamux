//! The size of a remote terminal's shell: connect at the pane's first grid size, send a later
//! one once it held, and after a show send none until the pane laid out again. Every drawn frame
//! compares the grid with the size the shell was told, so the two cannot stay apart (T-0407).

use std::time::Duration;

use gpui::App;
use ui::prelude::*;

use super::RemoteTerminal;
use crate::app::app_log;
use crate::terminals::terminal_size::{SizeStep, confirms, heal_line, heals, size_step, waits};

/// A new pane size goes to the shell once it held this long (two looks, T-0173). Output and input
/// never wait for it.
const SIZE_SETTLE: Duration = Duration::from_millis(100);

impl RemoteTerminal {
    /// The grid size the view laid out; 0 before it did.
    fn grid_size(&self, cx: &App) -> Option<(u16, u16)> {
        let content = self.terminal.read(cx).last_content();
        let cols = u16::try_from(content.columns).ok()?.min(1000);
        let rows = u16::try_from(content.screen_lines).ok()?.min(1000);
        Some((cols, rows))
    }

    /// The grid is not the size the shell was told, and no timer waits to look at it.
    fn left_behind(&self, now: Option<(u16, u16)>) -> bool {
        now.is_some_and(|now| heals(self.handle.is_some(), self.waiting, now, self.size))
    }

    /// The view laid out at another grid size than the last one looked at, or its shell was
    /// left at another size. Read only, so a paint can ask it.
    pub fn layout_changed(&self, cx: &App) -> bool {
        let now = self.grid_size(cx);
        now != self.laid || self.left_behind(now)
    }

    /// The view laid out at a new grid size: connect at it, or send it once it held.
    pub fn laid_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.grid_size(cx);
        // The same grid as at the last look: only the shell's size brought this look.
        if let Some(pane) = now.filter(|_| now == self.laid && self.left_behind(now)) {
            app_log::write(&heal_line(&self.label, self.size, pane));
        }
        self.laid = now;
        self.check_size(Some(window), cx);
    }

    /// Connects a terminal that never lays out, such as a hidden bench shell, at `size`.
    pub fn connect_unshown(
        &mut self,
        size: (u16, u16),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.handle.is_none() {
            self.connect_at(size, Some(window), cx);
        }
    }

    /// `window`: None from the settle timer; the terminal is then not built again for the width.
    fn connect_at(
        &mut self,
        size: (u16, u16),
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        self.size = size;
        self.unconfirmed = false;
        if let Some(window) = window {
            self.build_at(size.0, window, cx);
        }
        let (source, target) = (self.source.clone(), self.target.clone());
        self.connect(&source, &target, size, cx);
    }

    /// Connects once the view knows its size, so the shell starts at that size; later sends a
    /// new size once it settled. `window`: None from the settle timer.
    fn check_size(&mut self, window: Option<&mut Window>, cx: &mut Context<Self>) {
        let Some(now) = self.grid_size(cx) else {
            return;
        };
        // The timer must not act on a grid no layout produced, such as the one a screen swapped
        // in starts with. The next drawn frame looks again.
        if window.is_none() && Some(now) != self.laid {
            self.waiting = false;
            return;
        }
        let seen = self.seen.replace(now);
        match size_step(self.handle.is_some(), seen, now, self.size) {
            Some(SizeStep::Connect(size)) => self.connect_at(size, window, cx),
            Some(SizeStep::Resize(size)) => {
                self.size = size;
                self.tell_size(size);
            }
            // Shown again at the size its shell has: the shell hears nothing new.
            None if confirms(self.unconfirmed, now, self.size) => self.tell_size(now),
            None => {}
        }
        // A later layout or look starts a new wait; the older one then does nothing.
        self.settle += 1;
        self.waiting = waits(now, self.size);
        if self.waiting {
            let settle = self.settle;
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SIZE_SETTLE).await;
                this.update(cx, |this, cx| {
                    if this.settle == settle {
                        this.check_size(None, cx);
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    /// It came on screen. Its size is from before it was hidden and the pane may differ now, so
    /// the next layout looks at the size again, also when the grid is the same. A stale size
    /// sent here would resize the shell twice, and Claude Code draws everything again at each
    /// new width (T-0403).
    pub(super) fn came_on_screen(&mut self) {
        self.unconfirmed = self.handle.is_some();
        self.laid = None;
        self.waiting = false;
    }

    /// Another screen took the pane. Its grid is the old screen's until its first draw, so the
    /// size look starts again at that draw, and a timer that waits does nothing (T-0407).
    pub(super) fn screen_swapped(&mut self) {
        self.laid = None;
        self.settle += 1;
        self.waiting = false;
    }

    /// The pane laid out at `size`: the client may send it, and does when the shell has another.
    fn tell_size(&mut self, size: (u16, u16)) {
        self.unconfirmed = false;
        #[cfg(test)]
        super::sent::sized(size);
        if let Some(handle) = &self.handle {
            handle.resize(size.0, size.1);
        }
    }
}

#[cfg(test)]
#[path = "remote_terminal_size_tests.rs"]
mod tests;
