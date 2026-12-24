//! What Root follows of the dashboard: its new toasts, the refused token, and the parts that
//! the views drawn with Root read. A change of the feed notifies no view by itself (`tell`), so
//! a change that no view on screen shows draws no frame.

use futures::StreamExt;
use futures::channel::mpsc::UnboundedReceiver;
use gpui::{Action, Entity};
use ui::prelude::*;

use super::Root;
use crate::app::dashboard::Dashboard;
use crate::app::dashboard_data::{Generations, Part, Seen};
use crate::app::menu_bar::action_focus;
use crate::app::notify::open_from_outside;
use crate::app::shortcuts::{NewTask, OpenSettings, Quit};
use crate::app::status_menu::Pick;
use crate::components::dialog::DialogLayer;
use crate::components::menu::MenuLayer;
use crate::components::toast_rules::Toast;
use crate::components::toasts::push_toast;
use crate::palette::palette_layer::PaletteLayer;

/// The parts that every view drawn with Root follows by itself when it reads them: the open
/// workspace its own task's terminals, lines and preparing step, the Agents grid the terminals
/// and the lines. The usage shows only in cached views. Root draws for every other part.
const QUIET_PARTS: &[Part] = &[
    Part::Activity,
    Part::Usage,
    Part::Terminals,
    Part::Preparing,
];

/// What Root took from the dashboard so far.
#[derive(Debug, Default)]
pub(super) struct Followed {
    /// The id of the last dashboard toast shown, so each one shows once.
    toasts_shown: u64,
    refused: bool,
    parts: Seen,
    /// The open task when the task list hid; None: the list shows.
    hidden_open: Option<Option<String>>,
}

impl Followed {
    /// Follows whether the task list shows. True when it shows again and the open task is not
    /// the one open when it hid: the sidebar then shows that task's card (T-0444).
    pub(super) fn list_shown(&mut self, shown: bool, open: Option<&str>) -> bool {
        match (&self.hidden_open, shown) {
            (None, false) => {
                self.hidden_open = Some(open.map(str::to_owned));
                false
            }
            (Some(at_hide), true) => {
                let reveal = open.is_some() && at_hide.as_deref() != open;
                self.hidden_open = None;
                reveal
            }
            _ => false,
        }
    }

    /// The toasts not shown yet, and whether Root draws again. `layered`: a layer shows, which
    /// draws with Root and may read any part.
    fn take(
        &mut self,
        toasts: &[Toast],
        refused: bool,
        gens: &Generations,
        layered: bool,
    ) -> (Vec<Toast>, bool) {
        let fresh: Vec<Toast> = toasts
            .iter()
            .filter(|toast| toast.id > self.toasts_shown)
            .cloned()
            .collect();
        if let Some(last) = fresh.last() {
            self.toasts_shown = last.id;
        }
        let refused_changed = std::mem::replace(&mut self.refused, refused) != refused;
        let quiet: &[Part] = if layered { &[] } else { QUIET_PARTS };
        let parts_changed = self.parts.take(gens).any_but(quiet);
        let draw = !fresh.is_empty() || refused_changed || parts_changed;
        (fresh, draw)
    }
}

impl Root {
    /// Picks in the macOS menu bar item (T-0484) bring the window forward, then act there.
    pub(super) fn follow_menu_picks(
        mut picks: UnboundedReceiver<Pick>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |root, cx| {
            while let Some(pick) = picks.next().await {
                let done = root.update_in(cx, |root, window, cx| root.menu_pick(pick, window, cx));
                if done.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn menu_pick(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Self>) {
        // A status item click does not activate the app, unlike a notification click; this also
        // unhides it and brings it from another Space.
        cx.activate(true);
        window.activate_window();
        let action: Box<dyn Action> = match pick {
            Pick::Task(id) => {
                open_from_outside(&self.dashboard, &id, None, cx);
                return;
            }
            Pick::Open => return,
            Pick::NewTask => Box::new(NewTask),
            Pick::Settings => Box::new(OpenSettings),
            // Root's own Quit, so the question about unsaved drafts still shows.
            Pick::Quit => Box::new(Quit),
        };
        // With no focus, or one that is no longer drawn, it would start above every handler.
        let focus = window.focused(cx);
        if let Some(focus) = action_focus(focus.as_ref(), action.as_ref(), window, cx) {
            window.focus(&focus, cx);
        }
        window.dispatch_action(action, cx);
    }

    /// The view with the focus is not drawn any more: a removed button or edit box, a terminal
    /// whose shell another one replaced, or the opener of a layer that closed. An open dialog
    /// keeps the focus: from the workspace, Esc would act on the view behind it.
    pub(super) fn focus_lost(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(dialog) = DialogLayer::top_focus(cx) {
            let held = window.focused(cx);
            window.defer(cx, move |window, cx| {
                // Another view may have taken it meanwhile.
                if window.focused(cx) == held {
                    window.focus(&dialog, cx);
                }
            });
            return;
        }
        self.workspace
            .update(cx, |workspace, cx| workspace.take_lost_focus(window, cx));
    }

    /// The dashboard keeps its own toast queue; each new one shows once in the window's stack.
    pub(super) fn follow_dashboard(
        &mut self,
        dashboard: Entity<Dashboard>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let layered = self.layered(cx);
        let (fresh, draw) = {
            let dashboard = dashboard.read(cx);
            let data = &dashboard.data;
            let followed = &mut self.followed;
            followed.take(&dashboard.toasts.toasts, data.refused, &data.gens, layered)
        };
        for shown in fresh {
            push_toast(&shown.text, shown.tone, shown.detail, Vec::new(), cx);
        }
        self.after_refused(window, cx);
        // Settings turned the menu bar item on or off.
        let menu_bar = dashboard.read(cx).view().menu_bar;
        if cfg!(target_os = "macos") && menu_bar != self.notifier.menu_shown() {
            self.notifier.update_menu(&dashboard, cx);
        }
        if draw {
            cx.notify();
        }
    }

    /// A dialog, a menu, the palette, Settings, Sign in or a tool shows. They draw with Root
    /// and follow no part of their own.
    pub(super) fn layered(&self, cx: &App) -> bool {
        self.sign_in.is_some()
            || !matches!(self.tool, super::Tool::None)
            || self.dashboard.read(cx).settings.is_some()
            || DialogLayer::is_open(cx)
            || MenuLayer::is_open(cx)
            || PaletteLayer::is_open(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::toast_rules::{ToastTone, Toasts};

    #[test]
    fn draws_only_for_a_new_toast_or_a_change_of_the_refused_token() {
        let mut followed = Followed::default();
        let mut toasts = Toasts::default();
        let gens = Generations::default();
        // Nothing followed yet: the first look draws.
        assert!(followed.take(&toasts.toasts, false, &gens, false).1);
        assert!(!followed.take(&toasts.toasts, false, &gens, false).1);
        toasts.push("Saved.", ToastTone::Info, None, Vec::new());
        let (fresh, draw) = followed.take(&toasts.toasts, false, &gens, false);
        assert_eq!(fresh.len(), 1);
        assert!(draw);
        // The same toast is not news twice.
        assert!(!followed.take(&toasts.toasts, false, &gens, false).1);
        assert!(followed.take(&toasts.toasts, true, &gens, false).1);
        assert!(!followed.take(&toasts.toasts, true, &gens, false).1);
    }

    #[test]
    fn a_part_the_views_follow_themselves_draws_no_frame_unless_a_layer_shows() {
        let mut followed = Followed::default();
        let mut gens = Generations::default();
        followed.take(&[], false, &gens, false);
        for part in QUIET_PARTS {
            gens.bump(*part);
            assert!(!followed.take(&[], false, &gens, false).1, "{part:?}");
            // A dialog may show any part, and has no observer of its own.
            gens.bump(*part);
            assert!(followed.take(&[], false, &gens, true).1, "{part:?}");
        }
        // Root and the views drawn with it read the rest.
        for part in [Part::Tasks, Part::View, Part::Widths, Part::DiffStats] {
            gens.bump(part);
            assert!(followed.take(&[], false, &gens, false).1, "{part:?}");
        }
        // One batch of the feed with both: the loud part draws.
        gens.bump(Part::Usage);
        gens.bump(Part::Jobs);
        assert!(followed.take(&[], false, &gens, false).1);
    }

    /// T-0444: the list shown again shows the card of a task opened while it was hidden.
    #[test]
    fn the_list_shown_again_reveals_only_a_task_opened_while_it_was_hidden() {
        let mut followed = Followed::default();
        assert!(!followed.list_shown(true, Some("T-1")));
        // Hide and show with no open in between: the user's scroll stays.
        assert!(!followed.list_shown(false, Some("T-1")));
        assert!(!followed.list_shown(false, Some("T-1")));
        assert!(!followed.list_shown(true, Some("T-1")));
        // Another task opened while hidden: once, at the first show.
        assert!(!followed.list_shown(false, Some("T-1")));
        assert!(!followed.list_shown(false, Some("T-2")));
        assert!(followed.list_shown(true, Some("T-2")));
        assert!(!followed.list_shown(true, Some("T-2")));
        // Hidden with no task open, then one opened.
        assert!(!followed.list_shown(false, None));
        assert!(followed.list_shown(true, Some("T-3")));
        // A task closed while hidden: nothing to show.
        assert!(!followed.list_shown(false, Some("T-3")));
        assert!(!followed.list_shown(true, None));
    }
}
