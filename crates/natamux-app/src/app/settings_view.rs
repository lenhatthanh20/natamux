//! The Settings popup (T-0174, T-0306; docs/rust-phase3.md "Lean layout"): a nav with a search,
//! the app's pages (General, Appearance, Agents) and a page per project (`ProjectSettingsPage`).
//! It opens over the dashboard, which stays drawn under it. App settings apply at once; a project
//! page keeps its draft until Save or Discard, also while other pages show. The popup owns its
//! keys as a dialog does: Esc, Mod+Enter and a Tab ring.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use gpui::{Entity, FocusHandle, Focusable, KeyDownEvent, KeystrokeEvent, Subscription};
use ui::{ToggleButtonGroup, ToggleButtonGroupStyle, ToggleButtonSimple, prelude::*};

use super::dashboard::Dashboard;
use super::dashboard_data::{Part, Seen};
use super::settings_agents::AgentRows;
use super::settings_editor_font::EditorSizeRow;
use super::settings_file_types::FileTypesRows;
use super::settings_font::FontRows;
use super::settings_notify_command::NotifyCommandRow;
use super::settings_rules::{
    SettingRow, SettingsFocus, SettingsPage, page_title, search, shown_page,
};
use super::shortcut_sheet;
use super::shortcuts::AddProject;
use super::update::UpdateChanged;
use crate::components::dialog::DialogLayer;
use crate::components::form::text_editor;
use crate::components::input_rules::{DialogKey, dialog_key, ring_step, segment_step};
use crate::components::menu::press_of;
use crate::projects::project_settings_page::{Discarded, ProjectSettingsPage};
use crate::projects::repo_trust_dialog::rules::repo_name;
use crate::text_view::text_box::{TextBox, TextEvent};

const NAV_WIDTH: f32 = 232.;
/// The content of a page stays this wide on a wide window.
const PAGE_MAX: f32 = 760.;

#[path = "settings_nav.rs"]
mod nav;
use nav::{NavItem, nav_items};

pub struct SettingsView {
    dashboard: Entity<Dashboard>,
    focus: FocusHandle,
    search: TextBox,
    theme_focus: FocusHandle,
    light_focus: FocusHandle,
    dark_focus: FocusHandle,
    size_focus: FocusHandle,
    notify_focus: FocusHandle,
    notify_always_focus: FocusHandle,
    notify_background_focus: FocusHandle,
    flag_background_focus: FocusHandle,
    menu_bar_focus: FocusHandle,
    keep_awake_focus: FocusHandle,
    sidebar_ids_focus: FocusHandle,
    clean_focus: FocusHandle,
    root_folder_focus: FocusHandle,
    code_index_focus: FocusHandle,
    line_height_focus: FocusHandle,
    update_focus: FocusHandle,
    check_focus: FocusHandle,
    strict_focus: FocusHandle,
    ci_push_focus: FocusHandle,
    pub(super) notify_command: NotifyCommandRow,
    pub(super) font: FontRows,
    pub(super) editor_size: EditorSizeRow,
    pub(super) file_types: FileTypesRows,
    pub(super) agents: AgentRows,
    phone: PhoneRows,
    /// One stop per nav row. Grown while drawing.
    nav_stops: Vec<FocusHandle>,
    /// The project pages made so far, with their Discard subscription. They keep their drafts.
    projects: BTreeMap<String, (Entity<ProjectSettingsPage>, Subscription)>,
    _subscriptions: Vec<Subscription>,
}

impl SettingsView {
    pub fn new(dashboard: Entity<Dashboard>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = text_editor("Search settings", None, window, cx);
        let typing = search.subscribe(cx, |_, _, event, cx| {
            if event == TextEvent::Edited {
                cx.notify();
            }
        });
        // A project that is gone takes its page and draft with it. The pages show the projects
        // and the app settings of the view state.
        let mut seen = Seen::default();
        let follow = Dashboard::observe(&dashboard, cx, move |view, dashboard, cx| {
            let gens = dashboard.read(cx).data.gens;
            let changed = seen.take(&gens);
            if !changed.any(&[Part::Repos, Part::View]) {
                return;
            }
            let ids: BTreeSet<String> = dashboard
                .read(cx)
                .data
                .repos
                .iter()
                .map(|repo| repo.id.clone())
                .collect();
            view.projects.retain(|id, _| ids.contains(id));
            // A page lives until the project is gone, so a rename must reach it.
            for (id, (page, _)) in &view.projects {
                let name = repo_name(&dashboard.read(cx).data.repos, id);
                page.update(cx, |page, cx| page.set_repo_name(&name, cx));
            }
            cx.notify();
        });
        let notify_command = NotifyCommandRow::new(dashboard.clone(), window, cx);
        let font = FontRows::new(dashboard.clone(), window, cx);
        let editor_size = EditorSizeRow::new(dashboard.clone(), window, cx);
        let file_types = FileTypesRows::new(dashboard.clone(), window, cx);
        let agents = AgentRows::new(dashboard.clone(), cx);
        let phone = PhoneRows::new(dashboard.clone(), window, cx);
        let activation = cx.observe_window_activation(window, |view, window, cx| {
            if window.is_window_active() {
                view.phone.activated(cx);
            }
        });
        let keys = Self::watch_keys(cx);
        let updates = cx.observe_global::<UpdateChanged>(|_, cx| cx.notify());
        Self {
            dashboard,
            focus: cx.focus_handle(),
            search,
            theme_focus: cx.focus_handle().tab_stop(true),
            light_focus: cx.focus_handle().tab_stop(true),
            dark_focus: cx.focus_handle().tab_stop(true),
            size_focus: cx.focus_handle().tab_stop(true),
            notify_focus: cx.focus_handle(),
            notify_always_focus: cx.focus_handle(),
            notify_background_focus: cx.focus_handle(),
            flag_background_focus: cx.focus_handle().tab_stop(true),
            menu_bar_focus: cx.focus_handle(),
            keep_awake_focus: cx.focus_handle(),
            sidebar_ids_focus: cx.focus_handle(),
            clean_focus: cx.focus_handle(),
            root_folder_focus: cx.focus_handle(),
            code_index_focus: cx.focus_handle(),
            line_height_focus: cx.focus_handle().tab_stop(true),
            update_focus: cx.focus_handle(),
            check_focus: cx.focus_handle(),
            strict_focus: cx.focus_handle(),
            ci_push_focus: cx.focus_handle().tab_stop(true),
            notify_command,
            font,
            editor_size,
            file_types,
            agents,
            phone,
            nav_stops: Vec::new(),
            projects: BTreeMap::new(),
            _subscriptions: vec![typing, follow, keys, updates, activation],
        }
    }

    /// Esc, Mod+Enter and Tab while focus is in Settings and no dialog is over it, before the
    /// bindings of the views inside, as the dialog layer does for a dialog.
    fn watch_keys(cx: &mut Context<Self>) -> Subscription {
        let view = cx.weak_entity();
        cx.intercept_keystrokes(move |event: &KeystrokeEvent, window, cx| {
            let Some(view) = view.upgrade() else {
                return;
            };
            let this = view.read(cx);
            let shown = this.dashboard.read(cx).settings.is_some();
            if !shown || DialogLayer::is_open(cx) || !this.focus.contains_focused(window, cx) {
                return;
            }
            let Some(key) = dialog_key(press_of(&event.keystroke)) else {
                return;
            };
            cx.stop_propagation();
            window.defer(cx, move |window, cx| {
                view.update(cx, |view, cx| view.on_key(key, window, cx));
            });
        })
    }

    /// Moves the focus after Settings opened (Root, on `SettingsOpened`).
    pub fn show(&mut self, focus: SettingsFocus, window: &mut Window, cx: &mut Context<Self>) {
        // The view lives as long as the window: the saved extensions may be newer than the field.
        self.file_types.show_saved(window, cx);
        self.editor_size.show_saved(window, cx);
        self.notify_command.show_saved(window, cx);
        self.phone.hidden();
        let target = match (self.page(cx), focus) {
            (_, SettingsFocus::Font) => self.font.family.focus_handle(cx),
            (SettingsPage::Project(id), SettingsFocus::Page) => {
                self.ensure_project(&id, window, cx).focus_handle(cx)
            }
            _ => self.search.focus_handle(cx),
        };
        window.focus(&target, cx);
        cx.notify();
    }

    /// The page of a project, once Settings showed it.
    pub fn project_page(&self, id: &str) -> Option<Entity<ProjectSettingsPage>> {
        self.projects.get(id).map(|(page, _)| page.clone())
    }

    /// Asks for a pairing code on the Phone page (the shots).
    pub fn show_pairing(&mut self, cx: &mut Context<Self>) {
        self.phone.pair(cx);
    }

    /// Types `query` into the search (the shots).
    pub fn set_query(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.search.set_text(query, window, cx);
    }

    fn page(&self, cx: &App) -> SettingsPage {
        let dashboard = self.dashboard.read(cx);
        dashboard
            .settings
            .as_ref()
            .map_or(SettingsPage::Appearance, |page| {
                shown_page(page, &dashboard.data.repos)
            })
    }

    fn query(&self, cx: &App) -> String {
        self.search.text(cx)
    }

    fn ensure_project(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<ProjectSettingsPage> {
        if let Some(page) = self.project_page(id) {
            return page;
        }
        let page = SettingsPage::Project(id.to_owned());
        let name = page_title(&page, &self.dashboard.read(cx).data.repos);
        let (dashboard, repo_id) = (self.dashboard.clone(), id.to_owned());
        let page = cx.new(|cx| ProjectSettingsPage::new(dashboard, repo_id, name, window, cx));
        let repo = id.to_owned();
        let discarded = cx.subscribe_in(&page, window, move |_, _, _: &Discarded, window, cx| {
            // Dropping the page drops this subscription: done after the event.
            let (view, repo) = (cx.entity(), repo.clone());
            window.defer(cx, move |window, cx| {
                view.update(cx, |view, cx| view.reopen_project(&repo, window, cx));
            });
        });
        self.projects
            .insert(id.to_owned(), (page.clone(), discarded));
        page
    }

    /// After Discard: a new page from the file.
    fn reopen_project(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.projects.remove(id);
        let page = self.ensure_project(id, window, cx);
        window.focus(&page.focus_handle(cx), cx);
        cx.notify();
    }

    /// The project page on screen; None while a search shows its results.
    fn shown_project(&self, cx: &App) -> Option<Entity<ProjectSettingsPage>> {
        match self.page(cx) {
            SettingsPage::Project(id) if self.query(cx).trim().is_empty() => self.project_page(&id),
            _ => None,
        }
    }

    fn on_key(&mut self, key: DialogKey, window: &mut Window, cx: &mut Context<Self>) {
        let project = self.shown_project(cx);
        match key {
            DialogKey::Cancel => {
                if let Some(page) = &project
                    && (page.read(cx).busy()
                        || page.update(cx, |page, cx| page.closes_layer(window, cx)))
                {
                    return;
                }
                let searching = !self.query(cx).is_empty();
                if searching && self.search.focus_handle(cx).contains_focused(window, cx) {
                    self.search.clear(window, cx);
                    return;
                }
                self.dashboard
                    .update(cx, |dashboard, cx| dashboard.close_settings(cx));
            }
            DialogKey::Submit => {
                if let Some(page) = project.filter(|page| !page.read(cx).busy()) {
                    page.update(cx, |page, cx| page.save(window, cx));
                }
            }
            DialogKey::Next | DialogKey::Previous => {
                let ring = self.tab_ring(cx);
                let current = ring.iter().position(|h| h.contains_focused(window, cx));
                let back = key == DialogKey::Previous;
                if let Some(next) = ring_step(ring.len(), current, back) {
                    window.focus(&ring[next], cx);
                }
            }
        }
    }

    /// The search, the nav rows, then the stops of the page or of the results.
    fn tab_ring(&self, cx: &App) -> Vec<FocusHandle> {
        let repos = &self.dashboard.read(cx).data.repos;
        let mut ring = vec![self.search.focus_handle(cx)];
        ring.extend(self.nav_stops.iter().take(nav_items(repos).len()).cloned());
        if let Some(found) = search(&self.query(cx), repos) {
            for row in found.rows {
                ring.extend(self.row_stops(row, cx));
            }
            return ring;
        }
        match self.page(cx) {
            SettingsPage::General => {
                ring.extend([
                    self.notify_focus.clone(),
                    self.notify_always_focus.clone(),
                    self.notify_background_focus.clone(),
                ]);
                ring.extend(self.notify_command.stops(cx));
                ring.push(self.flag_background_focus.clone());
                if SettingRow::MenuBar.available() {
                    ring.push(self.menu_bar_focus.clone());
                }
                if SettingRow::KeepAwake.available() {
                    ring.push(self.keep_awake_focus.clone());
                }
                ring.extend([self.check_focus.clone(), self.update_focus.clone()]);
            }
            SettingsPage::Editor => {
                ring.extend(self.editor_size.stops(cx));
                ring.push(self.line_height_focus.clone());
                ring.push(self.root_folder_focus.clone());
                ring.extend([self.code_index_focus.clone(), self.clean_focus.clone()]);
                ring.extend(self.file_types.stops(cx));
            }
            SettingsPage::Appearance => {
                ring.extend([
                    self.theme_focus.clone(),
                    self.light_focus.clone(),
                    self.dark_focus.clone(),
                    self.size_focus.clone(),
                    self.sidebar_ids_focus.clone(),
                ]);
                ring.extend(self.font.stops(cx));
            }
            SettingsPage::Agents => ring.extend(self.agents.stops(cx)),
            SettingsPage::Security => {
                ring.push(self.strict_focus.clone());
                if self.dashboard.read(cx).data.security.strict {
                    ring.push(self.ci_push_focus.clone());
                }
            }
            SettingsPage::Phone => ring.extend(self.phone.stops(cx)),
            SettingsPage::Project(id) => {
                if let Some(page) = self.project_page(&id) {
                    ring.extend(page.read(cx).tab_ring(cx));
                }
            }
        }
        ring
    }

    fn row_stops(&self, row: SettingRow, cx: &App) -> Vec<FocusHandle> {
        match row {
            SettingRow::Notify => vec![self.notify_focus.clone()],
            SettingRow::NotifyAlways => vec![self.notify_always_focus.clone()],
            SettingRow::NotifyBackground => vec![self.notify_background_focus.clone()],
            SettingRow::NotifyCommand => self.notify_command.stops(cx),
            SettingRow::FlagBackground => vec![self.flag_background_focus.clone()],
            SettingRow::MenuBar => vec![self.menu_bar_focus.clone()],
            SettingRow::KeepAwake => vec![self.keep_awake_focus.clone()],
            SettingRow::UpdatesVersion => vec![self.check_focus.clone()],
            SettingRow::UpdatesAuto => vec![self.update_focus.clone()],
            SettingRow::EditorFontSize => self.editor_size.stops(cx),
            SettingRow::EditorLineHeight => vec![self.line_height_focus.clone()],
            SettingRow::ShowRootFolder => vec![self.root_folder_focus.clone()],
            SettingRow::CodeIndex => vec![self.code_index_focus.clone()],
            SettingRow::CleanOnSave => vec![self.clean_focus.clone()],
            SettingRow::Language => vec![self.file_types.pick_stop()],
            SettingRow::Extensions => vec![self.file_types.field_stop(cx)],
            SettingRow::Theme => vec![self.theme_focus.clone()],
            SettingRow::LightTheme => vec![self.light_focus.clone()],
            SettingRow::DarkTheme => vec![self.dark_focus.clone()],
            SettingRow::UiSize => vec![self.size_focus.clone()],
            SettingRow::SidebarIds => vec![self.sidebar_ids_focus.clone()],
            SettingRow::FontFamily => vec![self.font.family.focus_handle(cx)],
            SettingRow::FontSize => self.font.size_stops(cx),
            SettingRow::CustomAgents => Vec::new(),
        }
    }

    /// A nav row or a search result: shows the page, and drops the search.
    fn open_page(&mut self, page: SettingsPage, window: &mut Window, cx: &mut Context<Self>) {
        self.search.clear(window, cx);
        if let SettingsPage::Project(id) = &page {
            self.ensure_project(id, window, cx);
        }
        self.dashboard
            .update(cx, |dashboard, cx| dashboard.set_settings_page(page, cx));
    }

    fn pick(&mut self, item: &NavItem, window: &mut Window, cx: &mut Context<Self>) {
        match item {
            NavItem::Page(page) => self.open_page(page.clone(), window, cx),
            NavItem::Shortcuts => shortcut_sheet::open(window, cx),
            NavItem::AddProject => window.dispatch_action(Box::new(AddProject), cx),
        }
    }

    /// The X in the search bar.
    fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.clear(window, cx);
        window.focus(&self.search.focus_handle(cx), cx);
    }

    /// Up and Down move over the nav rows; Enter and Space open the focused one.
    fn nav_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self
            .nav_stops
            .iter()
            .position(|stop| stop.is_focused(window))
        else {
            return;
        };
        let items = nav_items(&self.dashboard.read(cx).data.repos);
        let next = match event.keystroke.key.as_str() {
            "up" => at.checked_sub(1),
            "down" => Some(at + 1).filter(|next| *next < items.len()),
            "enter" | "space" => {
                if let Some((item, _)) = items.get(at) {
                    cx.stop_propagation();
                    self.pick(item, window, cx);
                }
                return;
            }
            _ => return,
        };
        cx.stop_propagation();
        if let Some(next) = next.and_then(|next| self.nav_stops.get(next)) {
            window.focus(next, cx);
        }
    }
}

#[path = "settings_view_render.rs"]
mod render;

#[path = "settings_pages.rs"]
mod pages;

#[path = "settings_security.rs"]
mod security_page;

#[path = "settings_phone.rs"]
mod phone;
use phone::PhoneRows;

/// Text-only segmented control. Arrow keys and Home / End pick, as in `Segmented`.
fn segment<const N: usize>(
    name: &'static str,
    focus: &FocusHandle,
    labels: [&'static str; N],
    selected: usize,
    on_change: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let on_change = Rc::new(on_change);
    let buttons: [ToggleButtonSimple; N] = std::array::from_fn(|index| {
        let pick = on_change.clone();
        ToggleButtonSimple::new(labels[index], move |_, window, cx| pick(index, window, cx))
            .selected(index == selected)
    });
    div()
        .id(name)
        .flex_none()
        .track_focus(focus)
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            if let Some(next) = segment_step(N, selected, &event.keystroke.key) {
                if next != selected {
                    on_change(next, window, cx);
                }
                cx.stop_propagation();
            }
        })
        .child(
            ToggleButtonGroup::single_row(name, buttons)
                .style(ToggleButtonGroupStyle::Outlined)
                .selected_index(selected)
                .auto_width(),
        )
}

impl Focusable for SettingsView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
