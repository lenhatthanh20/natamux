//! The two symbol pickers of the index (T-0434), one dialog with two sources:
//! - Go to Definition with more than one answer: the rows are given, no search box;
//! - Go to symbol in workspace (Mod+T): a search box over the daemon's `symbols` route, asked
//!   again 100 ms after the last key. While the worktree is indexed, a muted top row says how far
//!   it is.
//!
//! Up and Down move, Enter or a click picks. The caller opens the file at the hit.

use std::rc::Rc;
use std::time::Duration;

use gpui::{
    DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent, ScrollStrategy,
    Subscription, Task, UniformListScrollHandle, uniform_list,
};
use natamux_proto::workspaces::symbols::SymbolHit;
use ui::{ListItem, ListItemSpacing, prelude::*};

use super::file_icon_view::file_icon;
use super::file_types::types_param;
use crate::app::dashboard::Dashboard;
use crate::app::jobs::percent;
use crate::components::dialog::{DialogFrame, DialogLayer, DialogSize, DialogView};
use crate::components::form::{input_box, text_editor};
use crate::text_view::text_box::{TextBox, TextEvent};

type OnPick = Rc<dyn Fn(SymbolHit, &mut Window, &mut App)>;

/// Rows shown at once before the list scrolls.
const MAX_SHOWN: f32 = 12.;
/// The wait after the last key before the daemon is asked.
const DEBOUNCE: Duration = Duration::from_millis(100);
/// How often the build's progress is read while the dialog shows it.
const POLL: Duration = Duration::from_secs(1);

pub const NO_QUERY: &str = "Type the name of a class, function or method.";
pub const NO_MATCH: &str = "No symbol matches.";
pub const FAILED: &str = "Could not search the symbols.";

/// The task the workspace picker asks about.
#[derive(Clone)]
struct Workspace {
    dashboard: Entity<Dashboard>,
    task_id: String,
    /// The user's file extensions for the daemon (`file_types::types_param`).
    types: String,
}

/// The muted top row while the worktree is indexed.
pub fn indexing_text(percent: u32) -> String {
    format!("Indexing\u{2026} {percent} %")
}

/// Opens the picker on the `hits` of Go to Definition; `on_pick` gets the picked one.
pub fn open_definitions(
    hits: Vec<SymbolHit>,
    on_pick: impl Fn(SymbolHit, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let picker = cx.new(|cx| SymbolPicker::new(None, None, hits, Rc::new(on_pick), cx));
    let focus = picker.read(cx).first_focus(cx);
    DialogLayer::open(picker, window, cx);
    window.focus(&focus, cx);
}

/// Opens Go to symbol in workspace for `task_id`.
pub fn open_workspace_symbols(
    dashboard: &Entity<Dashboard>,
    task_id: &str,
    on_pick: impl Fn(SymbolHit, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Entity<SymbolPicker> {
    let work = Workspace {
        dashboard: dashboard.clone(),
        task_id: task_id.to_owned(),
        types: types_param(cx),
    };
    let picker = cx.new(|cx| {
        let input = text_editor("Search symbols in the project", None, window, cx);
        let mut picker =
            SymbolPicker::new(Some(input), Some(work), Vec::new(), Rc::new(on_pick), cx);
        picker.poll_state(cx);
        picker
    });
    let first = picker.read(cx).first_focus(cx);
    DialogLayer::open(picker.clone(), window, cx);
    window.focus(&first, cx);
    picker
}

pub struct SymbolPicker {
    input: Option<TextBox>,
    workspace: Option<Workspace>,
    hits: Vec<SymbolHit>,
    /// The answer for the text typed came (so an empty list means "no match").
    searched: bool,
    failed: bool,
    truncated: bool,
    /// The percent of the build, while the worktree is indexed.
    progress: Option<u32>,
    active: usize,
    on_pick: OnPick,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    _edits: Option<Subscription>,
    _search: Option<Task<()>>,
    _state: Option<Task<()>>,
}

impl SymbolPicker {
    fn new(
        input: Option<TextBox>,
        workspace: Option<Workspace>,
        hits: Vec<SymbolHit>,
        on_pick: OnPick,
        cx: &mut Context<Self>,
    ) -> Self {
        let edits = input.as_ref().map(|input| {
            input.subscribe(cx, |this: &mut SymbolPicker, _, event, cx| {
                if event == TextEvent::Edited {
                    this.search(cx);
                }
            })
        });
        SymbolPicker {
            input,
            workspace,
            hits,
            searched: false,
            failed: false,
            truncated: false,
            progress: None,
            active: 0,
            on_pick,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
            _edits: edits,
            _search: None,
            _state: None,
        }
    }

    /// Types `text` into the search box: the `editor-workspace-symbols` shot.
    pub fn shot_query(&self, text: &str, window: &mut Window, cx: &mut App) {
        if let Some(input) = &self.input {
            input.set_text(text, window, cx);
        }
    }

    /// The search box, or the dialog itself when it has none.
    fn first_focus(&self, cx: &App) -> FocusHandle {
        match &self.input {
            Some(input) => input.focus_handle(cx),
            None => self.focus.clone(),
        }
    }

    fn query(&self, cx: &App) -> String {
        self.input
            .as_ref()
            .map_or_else(String::new, |input| input.text(cx).trim().to_owned())
    }

    /// Asks the daemon 100 ms after the last key; an older answer is dropped with its task.
    fn search(&mut self, cx: &mut Context<Self>) {
        let query = self.query(cx);
        let source = self
            .workspace
            .as_ref()
            .and_then(|work| work.dashboard.read(cx).source().cloned());
        let (Some(work), Some(source)) = (self.workspace.clone(), source) else {
            return;
        };
        self.active = 0;
        if query.is_empty() {
            self._search = None;
            (self.hits, self.searched, self.failed) = (Vec::new(), false, false);
            cx.notify();
            return;
        }
        self._search = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            let answer = source.symbols(&work.task_id, &query, &work.types).await;
            this.update(cx, |this, cx| {
                this.failed = answer.is_err();
                let list = answer.unwrap_or_default();
                (this.hits, this.truncated) = (list.hits, list.truncated);
                this.searched = true;
                this.active = 0;
                cx.notify();
            })
            .ok();
        }));
    }

    /// Reads the build's progress each second while it runs; when it ends the search is asked
    /// again, as the first answer may have come from a half-built index.
    fn poll_state(&mut self, cx: &mut Context<Self>) {
        let source = self
            .workspace
            .as_ref()
            .and_then(|work| work.dashboard.read(cx).source().cloned());
        let (Some(work), Some(source)) = (self.workspace.clone(), source) else {
            return;
        };
        self._state = Some(cx.spawn(async move |this, cx| {
            loop {
                let state = source.symbol_state(&work.task_id).await.ok();
                let building = state.as_ref().is_some_and(|state| state.state != "ready");
                let shown = state.map(|state| percent(state.done, state.total));
                let alive = this.update(cx, |this, cx| {
                    let was_building = this.progress.is_some();
                    this.progress = shown.filter(|_| building);
                    if was_building && !building && !this.query(cx).is_empty() {
                        this.search(cx);
                    }
                    cx.notify();
                });
                if alive.is_err() || !building {
                    break;
                }
                cx.background_executor().timer(POLL).await;
            }
        }));
    }

    fn pick(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hit) = self.hits.get(index).cloned() else {
            return;
        };
        cx.emit(DismissEvent);
        let on_pick = self.on_pick.clone();
        window.defer(cx, move |window, cx| on_pick(hit, window, cx));
    }

    fn step(&mut self, down: bool, cx: &mut Context<Self>) {
        let count = self.hits.len();
        if count == 0 {
            return;
        }
        self.active = if down {
            (self.active + 1) % count
        } else {
            (self.active + count - 1) % count
        };
        self.scroll
            .scroll_to_item(self.active, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        if keys.modifiers.modified() {
            return;
        }
        match keys.key.as_str() {
            "down" => self.step(true, cx),
            "up" => self.step(false, cx),
            "enter" => self.pick(self.active, window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// What the dialog says in place of rows.
    fn note(&self, cx: &App) -> Option<&'static str> {
        if !self.hits.is_empty() || self.workspace.is_none() {
            return None;
        }
        match (self.query(cx).is_empty(), self.failed, self.searched) {
            (true, _, _) => Some(NO_QUERY),
            (_, true, _) => Some(FAILED),
            (_, _, true) => Some(NO_MATCH),
            _ => None,
        }
    }

    fn render_list(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.hits.is_empty() {
            return None;
        }
        let (hits, active) = (self.hits.clone(), self.active);
        let shown = (hits.len() as f32).min(MAX_SHOWN);
        Some(
            uniform_list(
                "symbol-rows",
                hits.len(),
                cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                    range
                        .filter_map(|index| Some((index, hits.get(index)?)))
                        .map(|(index, hit)| this.render_row(index, hit, index == active, cx))
                        .collect()
                }),
            )
            .track_scroll(&self.scroll)
            .h(rems_from_px(28. * shown))
            .into_any_element(),
        )
    }

    fn render_row(
        &self,
        index: usize,
        hit: &SymbolHit,
        active: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let place = format!("{}:{}", hit.path, hit.row + 1);
        let with_icon = self.workspace.is_some();
        ListItem::new(("symbol-row", index))
            .inset(true)
            .spacing(ListItemSpacing::Sparse)
            .toggle_state(active)
            .on_click(cx.listener(move |this, _, window, cx| this.pick(index, window, cx)))
            .child(
                h_flex()
                    .min_w_0()
                    .gap_2()
                    .when(with_icon, |row| row.child(file_icon(&hit.path, cx)))
                    .child(
                        Label::new(hit.text.clone())
                            .size(LabelSize::Small)
                            .buffer_font(cx),
                    )
                    .children(hit.container.clone().map(|container| {
                        Label::new(container)
                            .size(LabelSize::XSmall)
                            .color(Color::Muted)
                    }))
                    .child(
                        Label::new(place)
                            .size(LabelSize::XSmall)
                            .color(Color::Muted)
                            .truncate(),
                    ),
            )
            .into_any_element()
    }
}

impl EventEmitter<DismissEvent> for SymbolPicker {}

impl Focusable for SymbolPicker {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl DialogView for SymbolPicker {
    fn size(&self) -> DialogSize {
        DialogSize::Medium
    }

    fn tab_ring(&self, cx: &App) -> Vec<FocusHandle> {
        vec![self.first_focus(cx)]
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pick(self.active, window, cx);
    }
}

impl Render for SymbolPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = |text: String| {
            div()
                .py_2()
                .child(Label::new(text).size(LabelSize::Small).color(Color::Muted))
        };
        let title = if self.workspace.is_some() {
            "Go to symbol in workspace"
        } else {
            "Go to definition"
        };
        let building = self.progress.map(|percent| muted(indexing_text(percent)));
        let note = self.note(cx).map(|text| muted(text.to_owned()));
        let frame = DialogFrame::new(title, cx.listener(|_, _, _, cx| cx.emit(DismissEvent)))
            .body_padded()
            .children(self.input.as_ref().map(|input| input_box(input, cx)))
            .children(building)
            .children(self.render_list(cx))
            .children(note);
        div()
            .key_context("Dialog")
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::on_key))
            .child(frame)
    }
}
