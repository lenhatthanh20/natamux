//! The app's own settings (theme, UI size, terminal font), the Settings page that shows them, and
//! the daemon the dashboard talks to. The settings are kept in `view.json` and applied at once
//! (`app/appearance.rs`).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use futures::StreamExt;
use gpui::{Entity, Subscription};
use natamux_proto::agents::custom::CustomAgent;
use natamux_proto::tasks::task::Task;
use serde_json::Value;
use ui::prelude::*;

use super::super::appearance;
use super::super::appearance_rules::clamp_zoom_level;
use super::super::dashboard_changes::latest_list_only;
use super::super::dashboard_data::{DashboardData, Link, Part, Seen};
use super::super::editor_font::EditorFont;
use super::super::flow_bench;
use super::super::settings_rules::{SettingsFocus, SettingsPage, page_to_open};
use super::super::source::{Feed, Rows, Source};
use super::super::theme_catalog::ThemeKind;
use super::super::view_rules::seen_results::{note_result, seen_results_after_list};
use super::super::view_rules::{seen_after_list, with_seen};
use super::super::view_state::ViewState;
use super::saves::Wait;
use super::{Dashboard, DashboardChange};
use crate::agents::agent_choices::{custom_agents_set_count, set_custom_agents};
use crate::components::label_colors;
use crate::components::toast_rules::ToastTone;
use crate::files::file_types::{Associations, types_text};
use crate::tasks::task_attention::Attention;
use crate::terminals::pane_rules::PaneLayout;

/// The toast when the daemon did not get the code index switch.
const INDEX_NOT_SAVED: &str = "The code index setting was not saved. Try again.";

/// Events that came together apply in one update, at most this many.
const BATCH_MAX: usize = 64;

/// The view state `start` read once (main.rs), and the folder it is saved to; None: never
/// saved, as for the fake data, which reuses real ids.
#[derive(Default)]
pub struct SavedView {
    pub view: ViewState,
    pub folder: Option<PathBuf>,
}

impl Dashboard {
    pub fn set_theme(&mut self, theme: &str, cx: &mut Context<Self>) {
        self.update_view(cx, |view| view.theme = theme.to_owned());
        appearance::apply(&self.view, cx);
    }

    /// The theme the light or the dark look shows.
    pub fn set_theme_of(&mut self, kind: ThemeKind, name: &str, cx: &mut Context<Self>) {
        self.update_view(cx, |view| view.themes = view.themes.with(kind, name));
        appearance::apply(&self.view, cx);
    }

    pub fn set_ui_size(&mut self, size: &str, cx: &mut Context<Self>) {
        self.update_view(cx, |view| view.ui_size = size.to_owned());
        appearance::apply(&self.view, cx);
    }

    /// The zoom keys' level, kept within its limits (`appearance_rules::clamp_zoom_level`).
    pub fn set_zoom_level(&mut self, level: i32, cx: &mut Context<Self>) {
        self.update_view(cx, |view| view.zoom_level = clamp_zoom_level(level));
        appearance::apply(&self.view, cx);
    }

    /// None: the terminals use the built-in font (Zed's buffer font).
    pub fn set_terminal_font(&mut self, font: Option<Value>, cx: &mut Context<Self>) {
        self.update_view(cx, |view| view.terminal_font = font);
        appearance::apply(&self.view, cx);
    }

    /// The user's list of the Agents grid; None goes back to the default list.
    pub fn set_agent_panes(&mut self, ids: Option<Vec<String>>, cx: &mut Context<Self>) {
        self.update_view(cx, |view| view.agent_panes = ids);
    }

    pub fn set_pane_layout(&mut self, layout: PaneLayout, cx: &mut Context<Self>) {
        self.update_view(cx, |view| view.pane_layout = layout);
    }

    /// The font size and line height of the code views and the diff (Settings > Editor > Font).
    pub fn set_editor_font(&mut self, font: EditorFont, cx: &mut Context<Self>) {
        self.update_view(cx, |view| view.editor_font = font);
        appearance::apply(&self.view, cx);
    }

    /// The user's file types (Settings > Editor > Languages), as `files/file_types.rs` reads them.
    pub fn set_file_associations(&mut self, map: Associations, cx: &mut Context<Self>) {
        self.update_view(cx, |view| view.file_associations = map);
        appearance::apply(&self.view, cx);
        self.send_index_settings(false, cx);
    }

    /// The switch of the code index (Settings > Editor, T-0468).
    pub fn toggle_code_index(&mut self, cx: &mut Context<Self>) {
        self.update_view(cx, |view| view.code_index = !view.code_index);
        appearance::apply(&self.view, cx);
        self.send_index_settings(true, cx);
    }

    /// The colour of a label on every task (T-0466); None goes back to its default. Views read the
    /// colours from a global, so it is set again and every window draws.
    pub fn set_label_color(&mut self, name: &str, index: Option<usize>, cx: &mut Context<Self>) {
        self.update_view(cx, |view| match index {
            Some(index) => view.set_label_color(name, index),
            None => view.reset_label_color(name),
        });
        label_colors::set_overrides(&self.view.label_colors, cx);
        cx.refresh_windows();
    }

    /// The daemon builds the code index with the user's file types before the first lookup, not
    /// at it: sent when the daemon is there and when a setting changes. The switch of the index
    /// goes after the types, so a turn-on builds with them. A failed send is harmless: each
    /// lookup carries the types, and the next connect sends both again. A switch the daemon did
    /// not get (`back`) goes back, with a toast, so the page does not show on while it is off.
    fn send_index_settings(&self, back: bool, cx: &mut Context<Self>) {
        let Some(source) = self.source.clone() else {
            return;
        };
        let types = types_text(&self.view.file_associations);
        let on = self.view.code_index;
        cx.spawn(async move |this, cx| {
            let _ = source.set_symbol_types(&types).await;
            let sent = source.set_symbol_index(on).await;
            if sent.is_ok() || !back {
                return;
            }
            this.update(cx, |this, cx| {
                // Another press changed the switch since: leave that one.
                if this.view.code_index == on {
                    this.update_view(cx, |view| view.code_index = !on);
                    appearance::apply(&this.view, cx);
                }
                this.toast(INDEX_NOT_SAVED, ToastTone::Error, None, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Shows Settings over main on `page`; None: the page on screen, else the last one. Root
    /// moves the focus (`focus`).
    pub fn open_settings(
        &mut self,
        page: Option<SettingsPage>,
        focus: SettingsFocus,
        cx: &mut Context<Self>,
    ) {
        let page = page_to_open(page, self.settings.as_ref(), &self.last_settings_page);
        self.set_settings_page(page, cx);
        cx.emit(DashboardChange::SettingsOpened(focus));
    }

    /// The Settings button of a project: its page, with the focus on it.
    pub fn open_project_settings(&mut self, repo_id: &str, cx: &mut Context<Self>) {
        let page = SettingsPage::Project(repo_id.to_owned());
        self.open_settings(Some(page), SettingsFocus::Page, cx);
    }

    /// A page of the Settings nav.
    pub fn set_settings_page(&mut self, page: SettingsPage, cx: &mut Context<Self>) {
        self.last_settings_page = page.clone();
        self.settings = Some(page);
        self.touch_view(cx);
    }

    /// Main shows again what it showed under Settings.
    pub fn close_settings(&mut self, cx: &mut Context<Self>) {
        if self.settings.take().is_some() {
            cx.emit(DashboardChange::SettingsClosed);
            self.touch_view(cx);
        }
    }

    /// Follows the feed again from the start: Retry of "Could not load tasks".
    pub fn watch(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.source.clone() else {
            return;
        };
        self.read_custom_agents(&source, cx);
        self.read_security(cx);
        self.send_index_settings(false, cx);
        let Feed { mut events, rows } = source.watch_dashboard();
        self.rows = Some(rows);
        self.data.link = Link::Loading;
        self.data.gens.bump(Part::Link);
        self._feed = Some(cx.spawn(async move |this, cx| {
            while let Some(first) = events.next().await {
                // The views follow the notify of the whole batch once.
                let mut batch = vec![first];
                while batch.len() < BATCH_MAX {
                    match events.try_recv() {
                        Ok(event) => batch.push(event),
                        Err(_) => break,
                    }
                }
                // `--bench-flows`: one sample per batch; its wall time covers the observers it
                // wakes.
                let timed = crate::perf::stats::timing_events().then(Instant::now);
                let applied = this.update(cx, |this, cx| {
                    for event in latest_list_only(batch) {
                        if let natamux_client::DashboardEvent::Terminals { task_id, .. } = &event {
                            let now = cx.background_executor().now();
                            this.data.list_came(task_id, now);
                        }
                        this.apply(event, cx);
                    }
                });
                if applied.is_err() {
                    break;
                }
                if let Some(started) = timed {
                    cx.update(|cx| flow_bench::event_applied(started.elapsed(), cx));
                }
            }
        }));
        self.touch_view(cx);
    }

    /// The custom agents of Settings > Agents. A failed read leaves the list unknown, so the page
    /// cannot save over the daemon's file; a read older than a save is dropped.
    fn read_custom_agents(&mut self, source: &Source, cx: &mut Context<Self>) {
        let answer = source.custom_agents();
        let asked = custom_agents_set_count();
        cx.spawn(async move |this, cx| {
            let Ok(list) = answer.await else {
                return;
            };
            this.update(cx, |this, cx| {
                if custom_agents_set_count() == asked {
                    this.use_custom_agents(list, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// The pickers show this list from now on (after a read, and after a save).
    pub fn use_custom_agents(&mut self, list: Vec<CustomAgent>, cx: &mut Context<Self>) {
        set_custom_agents(list);
        self.touch_view(cx);
    }

    /// After Sign in, or when the app's own daemon answered: the same views follow it.
    pub fn reconnect(&mut self, source: Arc<Source>, cx: &mut Context<Self>) {
        self.source = Some(source);
        // New data: every part changed, also for views that saw the old one.
        let mut gens = self.data.gens;
        gens.bump_all();
        self.data = DashboardData::default();
        self.data.gens = gens;
        self.watch(cx);
    }

    /// The app's own daemon did not start: the window says why, as for a start problem.
    pub fn start_failed(&mut self, reason: String, cx: &mut Context<Self>) {
        self.data.link = Link::Down {
            reason,
            retrying: false,
        };
        self.data.gens.bump(Part::Link);
        cx.notify();
    }

    /// The notify of the dashboard's own state (filter, sort, open task, view state, settings,
    /// toasts): views that read it draw again.
    pub(super) fn touch_view(&mut self, cx: &mut Context<Self>) {
        self.remember_task(cx);
        self.data.gens.bump(Part::View);
        cx.notify();
    }

    /// A key move or a click picked a task: only what shows the selection draws again.
    pub(super) fn touch_selection(&mut self, cx: &mut Context<Self>) {
        self.remember_task(cx);
        self.data.gens.bump(Part::Selection);
        cx.notify();
    }

    /// Keeps the open and the selected task for the next start. Until those of the last run are
    /// back, there is nothing newer to keep.
    fn remember_task(&mut self, cx: &mut Context<Self>) {
        let view = &mut self.view;
        let same = view.open_task == self.open_task && view.selected_task == self.selected;
        if self.resume || same {
            return;
        }
        view.open_task = self.open_task.clone();
        view.selected_task = self.selected.clone();
        self.save_view(cx);
    }

    /// The first task list came: the task open and the one selected when the app quit show again.
    pub(super) fn resume_task(&mut self, cx: &mut Context<Self>) {
        if !self.data.loaded || !std::mem::take(&mut self.resume) || self.agents_open {
            return;
        }
        let known = |id: &Option<String>| id.clone().filter(|id| self.data.task(id).is_some());
        let open = known(&self.view.open_task);
        let selected = known(&self.view.selected_task);
        if let Some(id) = open {
            // `open` closes Settings, which the user may have opened before the list came.
            let settings = self.settings.take();
            self.open(&id, cx);
            self.settings = settings;
        }
        if selected.is_some() {
            self.select(selected, cx);
        }
    }

    /// A panel edge moved: only what reads the widths draws again, and the file is written
    /// when the drag ended.
    pub(super) fn update_widths(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut ViewState),
    ) {
        change(&mut self.view);
        self.save_view_after(Wait::Settled, cx);
        self.data.gens.bump(Part::Widths);
        cx.notify();
    }

    /// The sidebar shows the open task's card (T-0444): after a notification click, or when the
    /// task list shows again after a task opened while it was hidden.
    pub fn reveal_open_task(&mut self, cx: &mut Context<Self>) {
        self.reveal_request = self.reveal_request.wrapping_add(1);
        self.tell(cx);
    }

    /// Tells the followers without a notify of the dashboard itself, so the window draws only
    /// when one of them asks for it.
    pub(super) fn tell(&mut self, cx: &mut Context<Self>) {
        self.signal.update(cx, |_, cx| cx.notify());
    }
}

impl Dashboard {
    /// Draws the view `V` again when one of `parts` changed, not on every dashboard notify.
    pub fn redraw_on<V: 'static>(
        dashboard: &Entity<Self>,
        parts: &'static [Part],
        cx: &mut Context<V>,
    ) -> Subscription {
        let mut seen = Seen::default();
        Self::observe(dashboard, cx, move |_, dashboard, cx| {
            let gens = dashboard.read(cx).data.gens;
            if seen.changed(&gens, parts) {
                cx.notify();
            }
        })
    }

    /// Calls `on_change` after each change of the dashboard, as `cx.observe` would. A view
    /// must follow the dashboard this way: a change of the feed notifies only the signal.
    pub fn observe<V: 'static>(
        dashboard: &Entity<Self>,
        cx: &mut Context<V>,
        mut on_change: impl FnMut(&mut V, Entity<Self>, &mut Context<V>) + 'static,
    ) -> Subscription {
        let signal = dashboard.read(cx).signal.clone();
        let dashboard = dashboard.downgrade();
        cx.observe(&signal, move |view, _, cx| {
            if let Some(dashboard) = dashboard.upgrade() {
                on_change(view, dashboard, cx);
            }
        })
    }

    /// `observe` for a follower that needs the window.
    pub fn observe_in<V: 'static>(
        dashboard: &Entity<Self>,
        window: &mut Window,
        cx: &mut Context<V>,
        mut on_change: impl FnMut(&mut V, Entity<Self>, &mut Window, &mut Context<V>) + 'static,
    ) -> Subscription {
        let signal = dashboard.read(cx).signal.clone();
        let dashboard = dashboard.downgrade();
        cx.observe_in(&signal, window, move |view, _, window, cx| {
            if let Some(dashboard) = dashboard.upgrade() {
                on_change(view, dashboard, window, cx);
            }
        })
    }

    /// One event of the feed, as `watch` applies it, for the tests of the views.
    #[cfg(test)]
    pub fn take_event(&mut self, event: natamux_client::DashboardEvent, cx: &mut Context<Self>) {
        self.apply(event, cx);
    }

    /// The feed's fallback poll waits while no window is active (window_watch.rs).
    pub fn set_feed_active(&self, active: bool) {
        if let Some(Rows::Daemon(rows)) = &self.rows {
            rows.set_active(active);
        }
    }

    /// The window came to the front or went to the back. Back in front, the open task's state is
    /// seen.
    pub fn set_window_active(&mut self, active: bool, cx: &mut Context<Self>) {
        self.window_active = active;
        let Some(task) = self.open_task.as_deref().and_then(|id| self.data.task(id)) else {
            return;
        };
        let seen = with_seen(&self.view.seen, &[(&task.id, task.state)], true);
        let mut results = self.view.seen_results.clone();
        note_result(&mut results, task, true);
        if active && (seen != self.view.seen || results != self.view.seen_results) {
            self.view.seen = seen;
            self.view.seen_results = results;
            self.save_view(cx);
            cx.notify();
        }
    }

    /// The clock and the user's limit for background work, for the quiet checks (T-0390).
    pub fn attention(&self, now_ms: i64) -> Attention {
        Attention::new(now_ms, self.view.flag_background_after_minutes)
    }

    /// The seen states and background results after a new task list. The open task is looked
    /// at only while the window is in front. With `one` None, every task of the list is marked;
    /// else only task `one`, which changed since the last list (`DashboardData::tasks_news`): the
    /// other tasks were looked at then.
    pub(super) fn mark_seen_after(&mut self, one: Option<&str>, cx: &mut Context<Self>) {
        let open = self.open_task.as_deref().filter(|_| self.window_active);
        let (seen, results) = match one {
            Some(id) => {
                // The open task too: the full list marks it at every event.
                let named: Vec<&Task> = [Some(id), open.filter(|open| *open != id)]
                    .into_iter()
                    .flatten()
                    .filter_map(|id| self.data.task(id))
                    .collect();
                let seen = seen_after_list(&self.view.seen, &named, open);
                let results = seen_results_after_list(&self.view.seen_results, &named, open);
                (seen, results)
            }
            None => {
                let tasks = &self.data.tasks;
                let seen = seen_after_list(&self.view.seen, tasks, open);
                let results = seen_results_after_list(&self.view.seen_results, tasks, open);
                (seen, results)
            }
        };
        if seen != self.view.seen || results != self.view.seen_results {
            self.view.seen = seen;
            self.view.seen_results = results;
            // An answer told late was drawn before, with the old marks.
            if one.is_none() {
                self.data.gens.bump(Part::View);
            }
            self.save_view_after(Wait::Later, cx);
        }
    }
}

#[path = "security.rs"]
mod security;

#[cfg(test)]
#[path = "dashboard_signal_tests.rs"]
mod signal_tests;
