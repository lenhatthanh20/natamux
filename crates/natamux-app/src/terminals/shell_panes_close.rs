//! The end of a pane's terminal: the user closes it, or starts a new one after it ended or was
//! refused.

use natamux_client::TerminalStatus;
use ui::prelude::*;

use super::ShellPanes;
use crate::terminals::pane_facts::focus_after_close;
use crate::terminals::terminal_cache::{TerminalCache, terminal_key};

impl ShellPanes {
    /// The button of a terminal that ended or could not start. An ended one keeps its last screen,
    /// and the new terminal gets a pane of its own. A refused one has nothing to keep: a new
    /// terminal takes its pane and its name.
    pub(super) fn start_after(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(task_id) = &self.task_id else {
            return;
        };
        let key = terminal_key(task_id, name);
        let status = TerminalCache::status(&key, cx);
        if !matches!(status, Some(TerminalStatus::Failed(_))) {
            self.add(cx);
            return;
        }
        TerminalCache::forget(&key, cx);
        self.focus_next = Some(name.to_owned());
        cx.notify();
    }

    pub(super) fn close(&mut self, name: String, window: &Window, cx: &mut Context<Self>) {
        let Some(task_id) = self.task_id.clone() else {
            return;
        };
        let key = terminal_key(&task_id, &name);
        let was_focused = TerminalCache::cached(&key, cx)
            .is_some_and(|terminal| terminal.read(cx).has_focus(window, cx));
        let was_shown = self.shown.as_deref() == Some(name.as_str());
        if was_focused || was_shown {
            let names = self.names(self.list(cx));
            let next = focus_after_close(&names, &name);
            if was_shown {
                self.shown = next.clone();
            }
            if was_focused {
                self.focus_next = next;
            }
        }
        TerminalCache::forget(&key, cx);
        self.added.retain(|each| *each != name);
        self.exited.remove(&name);
        self.closing.insert(name.clone());
        let failure = format!("Could not close Terminal {name}.");
        let answer = self.dashboard.update(cx, |dashboard, cx| {
            dashboard.end_terminal(&task_id, &name, failure, cx)
        });
        cx.spawn(async move |panes, cx| {
            let closed = answer.await.is_ok();
            panes
                .update(cx, |panes, cx| {
                    if !closed {
                        panes.closing.remove(&name);
                    }
                    cx.notify();
                })
                .ok();
        })
        .detach();
        cx.notify();
    }
}
