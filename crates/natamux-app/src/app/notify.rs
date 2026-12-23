//! The needs-you notifications (docs/ui-spec.md 4.12, `useTaskNotifications.ts`): when a task
//! starts to need the user, or becomes done, while the app window is not active, a system
//! notification names it, with the terminal that waits, and the alert sound plays. A click brings
//! the app forward and opens the task on that terminal. macOS shows none when the app does not
//! run from its bundle, as in a dev run. The Dock icon shows the needs-you count, plus idle tasks not seen since their turn ended, once macOS
//! allows badges (`dock_badge.rs`). The user's own command runs for each ring too, also with
//! notifications off or the window active (`notify_command.rs`). The screen-reader announcement
//! text is kept too; GPUI has no live region to speak it yet (`docs/rust-phase3.md`).

use futures::channel::mpsc::UnboundedReceiver;
use gpui::{AnyWindowHandle, Entity, Hsla, SystemNotification};
use natamux_proto::terminals::list::TerminalList;
use ui::prelude::*;

use super::dashboard::Dashboard;
use super::dock_badge::set_dock_badge;
use super::needs_you_announcer::NeedsYouAnnouncer;
use super::notify_command;
use super::notify_pull_request::all_rings;
use super::notify_rules::{
    Notification, Ring, States, badge_label, look_at_all, look_at_one, note_tag, plays_sound,
    tag_target, unread_count, with_terminal,
};
use super::status_menu::{Pick, StatusMenu};
use super::status_menu_rules::menu_model;
use crate::components::colors::state_colors;
use crate::tasks::task_attention::{needs_me_count, needs_me_refs};
use crate::tasks::task_rules::needs_me;

pub struct Notifier {
    /// None before the first list: opening the app does not ring.
    previous: Option<States>,
    pub announcer: NeedsYouAnnouncer,
    /// The Dock label last set; the Dock starts with none.
    badge: Option<String>,
    /// The macOS menu bar item (T-0484).
    status_menu: StatusMenu,
}

impl Notifier {
    /// The notifier and the picks of its menu bar item.
    pub fn new() -> (Notifier, UnboundedReceiver<Pick>) {
        let (status_menu, picks) = StatusMenu::new();
        let notifier = Notifier {
            previous: None,
            announcer: NeedsYouAnnouncer::default(),
            badge: None,
            status_menu,
        };
        (notifier, picks)
    }

    /// After each task list: the Dock count, the user's command for what changed, and a ring for
    /// it while the window is not active. `window` is the main window, which plays the sound.
    /// `changed`: the one task that changed since the last call, so only it is looked at again;
    /// None looks at every task.
    pub fn after_tasks(
        &mut self,
        dashboard: &Entity<Dashboard>,
        changed: &Option<String>,
        window: &Window,
        cx: &mut App,
    ) {
        // Borrowed from the dashboard in this block: the posts below need `cx` mutably.
        let (ring, quiet, command) = {
            let board = dashboard.read(cx);
            let (tasks, repos) = (&board.data.tasks, &board.data.repos);
            let (on, loaded) = (board.view().notify, board.data.loaded);
            let always = board.view().notify_always;
            let now = super::clock::now_ms();
            let waiting = needs_me_refs(tasks, board.attention(now));
            self.announcer.update(&waiting, loaded);
            let view = board.view();
            let unread = unread_count(tasks, &view.seen, &view.seen_results);
            self.set_badge(badge_label(waiting.len() + unread));
            self.update_menu(dashboard, cx);
            let one = changed.as_deref().and_then(|id| board.data.task(id));
            // With one changed task, `before` holds only that task as it was.
            let before = match (one, &mut self.previous) {
                (Some(task), Some(previous)) => look_at_one(previous, task),
                (_, previous) => match look_at_all(previous, tasks) {
                    Some(previous) => previous,
                    None => return,
                },
            };
            let quiet = !on || (window.is_window_active() && !always);
            let command = notify_command::active(&view.notify_command, board.notify_command_off());
            if quiet && command.is_none() {
                return;
            }
            let results = view.notify_background_results;
            let find = |id: &str| board.data.task(id);
            let ring = match one {
                Some(task) => all_rings(&before, std::slice::from_ref(task), repos, results, find),
                None => all_rings(&before, tasks, repos, results, find),
            };
            (ring, quiet, command)
        };
        if let Some(command) = command
            && !ring.is_empty()
        {
            let events = ring.iter().map(notify_command::event_of).collect();
            drop(notify_command::start(command, events));
        }
        if quiet {
            return;
        }
        for each in &ring {
            post_naming_terminal(dashboard, each, cx);
        }
        if plays_sound(&ring) {
            window.play_system_bell();
        }
    }

    /// After the user opened a task: an unread turn end it had is read now.
    pub fn after_open(&mut self, dashboard: &Entity<Dashboard>, cx: &App) {
        let board = dashboard.read(cx);
        let now = super::clock::now_ms();
        let waiting = needs_me_count(&board.data.tasks, board.attention(now));
        let view = board.view();
        let unread = unread_count(&board.data.tasks, &view.seen, &view.seen_results);
        self.set_badge(badge_label(waiting + unread));
        self.update_menu(dashboard, cx);
    }

    /// Draws the menu bar item from the task list, or takes it away when Settings turned it off.
    pub fn update_menu(&mut self, dashboard: &Entity<Dashboard>, cx: &App) {
        // Other systems have no menu bar item: skip building its rows.
        if !cfg!(target_os = "macos") {
            return;
        }
        let board = dashboard.read(cx);
        let view = board.view();
        if !view.menu_bar {
            self.status_menu.hide();
            return;
        }
        let at = board.attention(super::clock::now_ms());
        let color = |state| rgb_of(state_colors(state, cx).fg);
        let model = menu_model(&board.data.tasks, at, &view.seen, &view.seen_results, color);
        self.status_menu.show(&model);
    }

    /// Whether the menu bar item shows, so a change of the setting is seen at once.
    pub fn menu_shown(&self) -> bool {
        self.status_menu.is_shown()
    }

    fn set_badge(&mut self, label: Option<String>) {
        if self.badge != label {
            set_dock_badge(label.as_deref());
            self.badge = label;
        }
    }
}

/// 0xRRGGBB, for AppKit.
fn rgb_of(color: Hsla) -> u32 {
    let rgba = color.to_rgb();
    let byte = |value: f32| u32::from((value.clamp(0., 1.) * 255.).round() as u8);
    (byte(rgba.r) << 16) | (byte(rgba.g) << 8) | byte(rgba.b)
}

fn post(note: &Notification, tag: String, cx: &mut App) {
    cx.show_system_notification(SystemNotification {
        tag: tag.into(),
        title: note.title.clone().into(),
        body: note.body.clone().into(),
        actions: Vec::new(),
    });
}

/// The terminal that works on `stage`, the one that waits first when several do.
fn terminal_of(list: &TerminalList, stage: &str) -> Option<String> {
    let mut on_stage: Vec<_> = list
        .lanes
        .iter()
        .filter(|(_, lane)| lane.stage.as_deref() == Some(stage))
        .collect();
    on_stage.sort_by_key(|(_, lane)| !lane.state.is_some_and(needs_me));
    on_stage.first().map(|(name, _)| (*name).clone())
}

/// Posts the note with the terminal of its stage. The app keeps the terminals only of the tasks
/// it shows, so for another task it reads them first; without them the note names the task only.
fn post_naming_terminal(dashboard: &Entity<Dashboard>, ring: &Ring, cx: &mut App) {
    let Some(stage) = ring.stage.clone() else {
        post(&ring.note, note_tag(&ring.task_id, None), cx);
        return;
    };
    let finish = {
        let (note, task_id) = (ring.note.clone(), ring.task_id.clone());
        move |terminal: Option<String>, cx: &mut App| {
            let note = match &terminal {
                Some(terminal) => with_terminal(&note, terminal),
                None => note,
            };
            post(&note, note_tag(&task_id, terminal.as_deref()), cx);
        }
    };
    // A kept list that does not show the wait yet is old: an ended terminal may name the stage.
    let known = dashboard.read(cx).data.terminals.get(&ring.task_id);
    let fresh = known.filter(|list| {
        list.lanes.values().any(|lane| {
            lane.stage.as_deref() == Some(stage.as_str()) && lane.state.is_some_and(needs_me)
        })
    });
    if let Some(terminal) = fresh.and_then(|list| terminal_of(list, &stage)) {
        finish(Some(terminal), cx);
        return;
    }
    let read = dashboard.update(cx, |dashboard, cx| {
        dashboard.read_terminals(&ring.task_id, cx)
    });
    cx.spawn(async move |cx| {
        let terminal = read.await.ok().and_then(|list| terminal_of(&list, &stage));
        cx.update(|cx| finish(terminal, cx));
    })
    .detach();
}

/// A click on a notification brings the main window forward and opens the task it names, on the
/// terminal it names. A note of a task that is gone, or of no task, opens nothing.
pub fn follow_clicks(dashboard: &Entity<Dashboard>, main: AnyWindowHandle, cx: &App) {
    let dashboard = dashboard.downgrade();
    cx.on_system_notification_response(move |response, cx| {
        let Some(dashboard) = dashboard.upgrade() else {
            return;
        };
        let tag = response.tag.to_string();
        let (id, terminal) = tag_target(&tag);
        main.update(cx, |_, window, cx| {
            window.activate_window();
            open_from_outside(&dashboard, id, terminal, cx);
        })
        .ok();
    });
}

/// Opens the task a note or the menu bar item names, on `terminal` when given, and scrolls the
/// sidebar to it. The caller brings the window forward first.
pub fn open_from_outside(
    dashboard: &Entity<Dashboard>,
    id: &str,
    terminal: Option<&str>,
    cx: &mut App,
) {
    dashboard.update(cx, |dashboard, cx| {
        match terminal {
            Some(terminal) => dashboard.open_shell(id, Some(terminal.to_owned()), cx),
            None => dashboard.open(id, cx),
        }
        if dashboard.open_task.as_deref() == Some(id) {
            dashboard.reveal_open_task(cx);
        }
    });
}

#[cfg(all(test, unix))]
#[path = "notify_tests.rs"]
mod tests;
