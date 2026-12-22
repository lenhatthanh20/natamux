//! The find bar of a terminal pane (docs/ui-spec.md 4.23, `features/terminals/TerminalFind.tsx`):
//! Mod+F in a focused terminal opens it at the top right of that pane. It searches as the user
//! types or flips Match case or Use regular expression; Enter and Shift+Enter step through the
//! matches, Esc closes it and gives the keyboard back to the terminal.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui::{
    ClickEvent, Entity, EntityId, EventEmitter, FocusHandle, Focusable, KeyContext, Subscription,
};
use ui::{Tooltip, prelude::*};

use super::find_rules::{FindResults, find_count_label, find_pattern};
use super::pane_header::icon_button;
use super::remote_terminal::RemoteTerminal;
use super::term::model::TermEvent;
use super::terminal_cache::TerminalCache;
use crate::app::commands::TERMINAL_FIND;
use crate::app::shortcuts::{Back, FindNext, FindPrevious};
use crate::components::chips::tip_with_keys;
use crate::components::form::text_editor;
use crate::text_view::text_box::{TextBox, TextEvent};

/// What the count says for `MAX_MATCHES`, which a test keeps in step.
const MOST: &str = "10,000+";
/// A search starts once the term has been the same this long, so typing a word scans once.
const FIND_WAIT: Duration = Duration::from_millis(120);

/// The bar closed: the pane gives the keyboard back to its terminal.
pub struct FindClosed;

/// Mod+F in a pane: opens its find bar, or focuses the open one. Closing it gives the keyboard
/// back to the terminal.
pub fn open_find<V: 'static>(
    key: String,
    terminal: Entity<RemoteTerminal>,
    window: &mut Window,
    cx: &mut Context<V>,
) {
    let find = match TerminalCache::find(&key, cx) {
        Some(find) => find,
        None => {
            let find = cx.new(|cx| TerminalFind::new(terminal.clone(), window, cx));
            let back = terminal.clone();
            let closed = key.clone();
            cx.subscribe_in(&find, window, move |_, _, _: &FindClosed, window, cx| {
                TerminalCache::set_find(&closed, None, cx);
                let focus = back.read(cx).view.focus_handle(cx);
                window.focus(&focus, cx);
                cx.notify();
            })
            .detach();
            TerminalCache::set_find(&key, Some(find.clone()), cx);
            find
        }
    };
    find.update(cx, |find, cx| find.focus(window, cx));
    cx.notify();
}

pub struct TerminalFind {
    /// Not Zed's terminal: a snapshot can swap the shown screen (T-0210).
    terminal: Entity<RemoteTerminal>,
    field: TextBox,
    match_case: bool,
    regex: bool,
    results: Option<FindResults>,
    /// Bumped on each new search, so a slow answer of an old one is dropped.
    search: u64,
    /// Set to stop the scan of the search before.
    cancel: Arc<AtomicBool>,
    /// More than `MAX_MATCHES` were found; only those are shown.
    capped: bool,
    /// The bar was closed: late events of the screen start no new scan.
    shut: bool,
    /// The screen the bar listens to, and its subscription. A snapshot swaps the screen.
    watched: Option<(EntityId, Subscription)>,
    /// How many scans started, for the tests.
    #[cfg(test)]
    scans: usize,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<FindClosed> for TerminalFind {}

impl TerminalFind {
    pub fn new(
        terminal: Entity<RemoteTerminal>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let field = text_editor("Find", None, window, cx);
        let edits = field.subscribe(cx, |find, _, event, cx| {
            if event == TextEvent::Edited {
                find.run(cx);
            }
        });
        let swaps = cx.observe(&terminal, |find, _, cx| find.follow_screen(cx));
        let mut find = TerminalFind {
            terminal,
            field,
            match_case: false,
            regex: false,
            results: None,
            search: 0,
            cancel: Arc::new(AtomicBool::new(false)),
            capped: false,
            shut: false,
            watched: None,
            #[cfg(test)]
            scans: 0,
            _subscriptions: vec![edits, swaps],
        };
        find.follow_screen(cx);
        find
    }

    /// Listens to the shown screen. A new screen (snapshot) or new output scans again.
    fn follow_screen(&mut self, cx: &mut Context<Self>) {
        let model = self.terminal.read(cx).terminal().clone();
        if self
            .watched
            .as_ref()
            .is_some_and(|(id, _)| *id == model.entity_id())
        {
            return;
        }
        let first = self.watched.is_none();
        let listen = cx.subscribe(&model, |find, _, event: &TermEvent, cx| {
            if matches!(event, TermEvent::Wakeup | TermEvent::OutputReplaced) {
                find.scan_again(cx);
            }
        });
        self.watched = Some((model.entity_id(), listen));
        if !first {
            self.scan_again(cx);
        }
    }

    /// The text changed under the matches. Each event starts the wait again, so a burst of
    /// output scans once. The active match stays when it still exists.
    fn scan_again(&mut self, cx: &mut Context<Self>) {
        if self.shut || self.term(cx).is_empty() {
            return;
        }
        let keep = self.results.and_then(|(index, _)| index);
        self.run_keeping(keep, cx);
    }

    /// Opening again keeps the term and selects it, as the web's bar does on Mod+F.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.field.select_all(window, cx);
        let focus = self.field.focus_handle(cx);
        window.focus(&focus, cx);
    }

    /// Types a term, as the user would: the `terminal-find` shot.
    pub fn set_term(&mut self, term: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.field.set_text(term, window, cx);
    }

    fn term(&self, cx: &App) -> String {
        self.field.text(cx)
    }

    /// A new search: the scan before stops at once, and this one starts after `FIND_WAIT`
    /// unless the term changes again.
    fn run(&mut self, cx: &mut Context<Self>) {
        self.run_keeping(None, cx);
    }

    fn run_keeping(&mut self, keep: Option<usize>, cx: &mut Context<Self>) {
        let search = self.new_search();
        let cancel = self.cancel.clone();
        let pattern = find_pattern(&self.term(cx), self.match_case, self.regex);
        if pattern.is_empty() {
            self.show_none(false, cx);
            return;
        }
        cx.spawn(async move |find, cx| {
            cx.background_executor().timer(FIND_WAIT).await;
            let scan = find.update(cx, |find, cx| {
                if find.search != search {
                    return None;
                }
                #[cfg(test)]
                {
                    find.scans += 1;
                }
                let scan = find
                    .terminal
                    .update(cx, |terminal, cx| terminal.find_until(&pattern, cancel, cx));
                if scan.is_none() {
                    // A regex that does not parse: nothing matches.
                    find.show_none(true, cx);
                }
                scan
            });
            let Some(found) = scan.ok().flatten() else {
                return;
            };
            // None: a newer search stopped this one.
            let Some(found) = found.await else {
                return;
            };
            find.update(cx, |find, cx| {
                if find.search != search {
                    return;
                }
                let count = found.matches.len();
                // The kept one is not scrolled to again: new output must not pull the view.
                let kept = keep.filter(|index| *index < count);
                find.terminal.update(cx, |terminal, cx| match kept {
                    Some(_) => terminal.replace_matches(found.matches, cx),
                    None => terminal.set_matches(found.matches, cx),
                });
                find.results = Some((kept.or((count > 0).then_some(0)), count));
                find.capped = found.capped;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Stops the scan before and gives the number of the new search.
    fn new_search(&mut self) -> u64 {
        self.search += 1;
        self.cancel.store(true, Ordering::Relaxed);
        self.cancel = Arc::new(AtomicBool::new(false));
        self.search
    }

    /// No matches: "No results" when `typed`, else nothing.
    fn show_none(&mut self, typed: bool, cx: &mut Context<Self>) {
        self.terminal
            .update(cx, |terminal, cx| terminal.set_matches(Vec::new(), cx));
        self.results = typed.then_some((None, 0));
        self.capped = false;
        cx.notify();
    }

    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some((index, count)) = self.results else {
            return;
        };
        if count == 0 || self.term(cx).is_empty() {
            return;
        }
        let next = match (index, forward) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(index), true) => (index + 1) % count,
            (Some(index), false) => (index + count - 1) % count,
        };
        self.terminal
            .update(cx, |terminal, cx| terminal.activate_match(next, cx));
        self.results = Some((Some(next), count));
        cx.notify();
    }

    fn next(&mut self, _: &FindNext, _: &mut Window, cx: &mut Context<Self>) {
        self.step(true, cx);
    }

    fn previous(&mut self, _: &FindPrevious, _: &mut Window, cx: &mut Context<Self>) {
        self.step(false, cx);
    }

    fn close(&mut self, _: &Back, _: &mut Window, cx: &mut Context<Self>) {
        self.shut(cx);
    }

    fn shut(&mut self, cx: &mut Context<Self>) {
        self.shut = true;
        self.new_search();
        self.terminal
            .update(cx, |terminal, cx| terminal.clear_matches(cx));
        cx.emit(FindClosed);
    }

    fn toggle(&mut self, regex: bool, cx: &mut Context<Self>) {
        if regex {
            self.regex = !self.regex;
        } else {
            self.match_case = !self.match_case;
        }
        self.run(cx);
    }
}

/// "3 of 12", or "3 of 10,000+" when the scan stopped at `MAX_MATCHES` (V3).
fn count_label(term: &str, results: Option<FindResults>, capped: bool) -> String {
    match results {
        Some((index, count)) if capped && count > 0 && !term.is_empty() => match index {
            Some(index) => format!("{} of {MOST}", index + 1),
            None => format!("{MOST} found"),
        },
        _ => find_count_label(term, results),
    }
}

impl Focusable for TerminalFind {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.field.focus_handle(cx)
    }
}

impl Render for TerminalFind {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        let count = count_label(&self.term(cx), self.results, self.capped);
        let toggle = |id: &'static str, icon: &str, tip: &'static str, on: bool, regex: bool| {
            icon_button(id, icon)
                .toggle_state(on)
                .tooltip(Tooltip::text(tip))
                .on_click(cx.listener(move |find, _: &ClickEvent, _, cx| find.toggle(regex, cx)))
        };
        let mut context = KeyContext::new_with_defaults();
        context.add(TERMINAL_FIND);
        h_flex()
            .key_context(context)
            .on_action(cx.listener(Self::next))
            .on_action(cx.listener(Self::previous))
            .on_action(cx.listener(Self::close))
            .occlude()
            .max_w_full()
            .min_w_0()
            .gap_1()
            .p_1()
            .rounded_md()
            .border_1()
            .border_color(colors.border)
            .bg(colors.elevated_surface_background)
            .elevation_2(cx)
            .child(
                h_flex()
                    .w(px(200.))
                    .min_w(px(48.))
                    .flex_shrink(1.)
                    .h(px(24.))
                    .px_1p5()
                    .gap_1()
                    .rounded_sm()
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.editor_background)
                    .child(div().flex_1().min_w_0().child(self.field.clone()))
                    .child(
                        Label::new(count)
                            .size(LabelSize::XSmall)
                            .color(Color::Muted)
                            .single_line(),
                    ),
            )
            .child(toggle(
                "find-case",
                "case-sensitive",
                "Match case",
                self.match_case,
                false,
            ))
            .child(toggle(
                "find-regex",
                "regex",
                "Use regular expression",
                self.regex,
                true,
            ))
            .child(
                icon_button("find-previous", "chevron-up")
                    .tooltip(tip_with_keys("Previous match", "Shift+Enter"))
                    .on_click(cx.listener(|find, _: &ClickEvent, _, cx| find.step(false, cx))),
            )
            .child(
                icon_button("find-next", "chevron-down")
                    .tooltip(tip_with_keys("Next match", "Enter"))
                    .on_click(cx.listener(|find, _: &ClickEvent, _, cx| find.step(true, cx))),
            )
            .child(
                icon_button("find-close", "x")
                    .tooltip(tip_with_keys("Close find", "Escape"))
                    .on_click(cx.listener(|find, _: &ClickEvent, _, cx| find.shut(cx))),
            )
    }
}

#[cfg(test)]
#[path = "terminal_find_tests.rs"]
mod tests;
