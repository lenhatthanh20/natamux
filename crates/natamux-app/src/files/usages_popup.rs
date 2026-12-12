//! The usages popup and Choose Declaration (T-0443): one popup view at the name the caret is on.
//! Header (36 px), rows (24 px, up to 20 before the list scrolls) and, for usages, a footer with
//! the selected row's full path. Up, Down, PageUp, PageDown, Home, End, Enter and Esc; a click on
//! a row jumps; typing selects the next row that holds the text and marks it in every row.
//! `components/popup_layer.rs` places it and closes it on a click outside.

use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

use gpui::{
    DismissEvent, EventEmitter, FocusHandle, Focusable, FontWeight, KeyDownEvent, ScrollStrategy,
    Task, UniformListScrollHandle, uniform_list,
};
use ui::prelude::*;

use super::nav_history::Place;
use super::usages_rows::{
    DeclRow, Item, MORE_DECLARATIONS, MORE_USAGES, OUT_OF_TIME, Page, ROW_HEIGHT, RowLook,
    SEARCHING, UsageRow, declaration_row, first_selected, note_row, path_column_px, popup_width,
    select_by_text, short_path, status_text, text_matches, usage_row,
};
use crate::components::popup_layer::PopupLayer;
use crate::components::spinner::Spinner;
use crate::text_view::code_jump::NameAnchor;

/// Rows shown at once before the list scrolls.
const MAX_ROWS: usize = 20;
/// How far PageUp and PageDown move.
const PAGE: usize = 10;
const HEADER_HEIGHT: f32 = 36.;

pub type PageFuture = Pin<Box<dyn Future<Output = Result<Page, String>>>>;
/// Asks the page after a path (the last page's `next`).
pub type Fetch = Rc<dyn Fn(String) -> PageFuture>;
pub type OnPick = Rc<dyn Fn(Place, &mut Window, &mut App)>;
/// A failed page: the reason, for a toast.
pub type OnError = Rc<dyn Fn(String, &mut App)>;

/// The two parts of the usages header: bold kind and name, muted folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    pub bold: String,
    pub muted: String,
}

/// What the popup shows first.
pub struct Shown {
    pub head: Head,
    pub rows: Vec<UsageRow>,
    pub next: Option<String>,
    pub timed_out: bool,
    /// A request runs: the spinner shows, and "Searching…" while there is no row.
    pub loading: bool,
}

/// What the popup calls back.
pub struct Hooks {
    pub on_pick: OnPick,
    pub on_error: OnError,
    /// None: no next page.
    pub fetch: Option<Fetch>,
}

enum Mode {
    Usages(Head),
    Declarations { cut: bool },
}

enum Line {
    Item(usize),
    More,
    Note(&'static str),
}

pub struct UsagesPopup {
    mode: Mode,
    items: Vec<Item>,
    more: Option<String>,
    timed_out: bool,
    loading: bool,
    selected: usize,
    typed: String,
    hooks: Hooks,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    _task: Option<Task<()>>,
}

/// Opens the usages popup under the name at `anchor`.
pub fn open_usages(
    shown: Shown,
    hooks: Hooks,
    anchor: Option<NameAnchor>,
    window: &mut Window,
    cx: &mut App,
) -> gpui::Entity<UsagesPopup> {
    let items: Vec<Item> = shown.rows.into_iter().map(Item::Usage).collect();
    let selected = first_selected(&items);
    let popup = cx.new(|cx| UsagesPopup {
        mode: Mode::Usages(shown.head),
        items,
        more: shown.next,
        timed_out: shown.timed_out,
        loading: shown.loading,
        selected,
        typed: String::new(),
        hooks,
        scroll: UniformListScrollHandle::new(),
        focus: cx.focus_handle(),
        _task: None,
    });
    PopupLayer::open(popup.clone(), anchor, window, cx);
    popup
}

/// Opens Choose Declaration under the name at `anchor`; `cut` says the answer was cut.
pub fn open_declarations(
    rows: Vec<DeclRow>,
    cut: bool,
    on_pick: OnPick,
    anchor: Option<NameAnchor>,
    window: &mut Window,
    cx: &mut App,
) {
    let hooks = Hooks {
        on_pick,
        on_error: Rc::new(|_, _| {}),
        fetch: None,
    };
    let popup = cx.new(|cx| UsagesPopup {
        mode: Mode::Declarations { cut },
        items: rows.into_iter().map(Item::Declaration).collect(),
        more: None,
        timed_out: false,
        loading: false,
        selected: 0,
        typed: String::new(),
        hooks,
        scroll: UniformListScrollHandle::new(),
        focus: cx.focus_handle(),
        _task: None,
    });
    PopupLayer::open(popup, anchor, window, cx);
}

impl UsagesPopup {
    /// The first answer of a search that was slow: the popup was open with "Searching…".
    pub fn fill(&mut self, page: Page, cx: &mut Context<Self>) {
        self.items = page.rows.into_iter().map(Item::Usage).collect();
        self.more = page.next;
        self.timed_out = page.timed_out;
        self.loading = false;
        self.selected = first_selected(&self.items);
        cx.notify();
    }

    /// The search failed or found nothing: the owner closes the popup.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    /// The rows after the ones shown; the first new row is selected.
    fn add_page(&mut self, page: Page, cx: &mut Context<Self>) {
        let first_new = self.items.len();
        self.items.extend(page.rows.into_iter().map(Item::Usage));
        self.more = page.next;
        self.timed_out = page.timed_out;
        self.loading = false;
        self.select(first_new, cx);
    }

    fn ask_more(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(fetch), Some(after)) = (self.hooks.fetch.clone(), self.more.clone()) else {
            return;
        };
        self.loading = true;
        cx.notify();
        let answer = fetch(after);
        self._task = Some(cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            this.update(cx, |this, cx| match answer {
                Ok(page) => this.add_page(page, cx),
                Err(message) => {
                    this.loading = false;
                    cx.notify();
                    (this.hooks.on_error)(message, cx);
                }
            })
            .ok();
        }));
    }

    /// The result rows, for the flow tests.
    #[cfg(test)]
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// The rows of the list: results, the "more usages" row and the muted notes.
    fn lines(&self) -> Vec<Line> {
        let mut lines: Vec<Line> = (0..self.items.len()).map(Line::Item).collect();
        lines.extend(self.more.iter().map(|_| Line::More));
        if self.items.is_empty() && self.loading {
            lines.push(Line::Note(SEARCHING));
        }
        if self.timed_out {
            lines.push(Line::Note(OUT_OF_TIME));
        }
        if matches!(self.mode, Mode::Declarations { cut: true }) {
            lines.push(Line::Note(MORE_DECLARATIONS));
        }
        lines
    }

    /// How many rows can be selected: the results and the "more usages" row.
    fn pickable(&self) -> usize {
        self.items.len() + usize::from(self.more.is_some())
    }

    fn select(&mut self, row: usize, cx: &mut Context<Self>) {
        self.selected = row.min(self.pickable().saturating_sub(1));
        self.scroll
            .scroll_to_item(self.selected, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn pick(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        if row >= self.items.len() {
            self.ask_more(window, cx);
            return;
        }
        let Some(place) = self.items.get(row).map(|item| item.place().clone()) else {
            return;
        };
        cx.emit(DismissEvent);
        let on_pick = self.hooks.on_pick.clone();
        window.defer(cx, move |window, cx| on_pick(place, window, cx));
    }

    /// Type to select: the next row from the selected one that holds the text.
    fn typed_changed(&mut self, cx: &mut Context<Self>) {
        let fields: Vec<Vec<String>> = self.items.iter().map(Item::fields).collect();
        let typed = self.typed.clone();
        let holds = |row: usize| fields.get(row).is_some_and(|f| text_matches(f, &typed));
        match select_by_text(self.items.len(), self.selected, holds) {
            Some(row) if !self.typed.is_empty() => self.select(row, cx),
            _ => cx.notify(),
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        let held = &keys.modifiers;
        if held.control || held.alt || held.platform || held.function {
            return;
        }
        let last = self.pickable().saturating_sub(1);
        match keys.key.as_str() {
            "up" => self.select(self.selected.saturating_sub(1), cx),
            "down" => self.select(self.selected + 1, cx),
            "pageup" => self.select(self.selected.saturating_sub(PAGE), cx),
            "pagedown" => self.select(self.selected + PAGE, cx),
            "home" => self.select(0, cx),
            "end" => self.select(last, cx),
            "enter" => self.pick(self.selected, window, cx),
            "escape" => cx.emit(DismissEvent),
            "backspace" => {
                self.typed.pop();
                cx.notify();
            }
            _ => {
                let text = keys
                    .key_char
                    .as_deref()
                    .filter(|text| !text.is_empty() && !text.chars().any(char::is_control));
                let Some(text) = text else {
                    return;
                };
                self.typed.push_str(text);
                self.typed_changed(cx);
            }
        }
        cx.stop_propagation();
    }

    /// The longest line and short path of the rows, in chars, for the width.
    fn widest(&self) -> (usize, usize) {
        let chars = |text: &str| text.chars().count();
        self.items
            .iter()
            .fold((0, 0), |(line, path), item| match item {
                Item::Usage(row) => (
                    line.max(chars(&row.line_text)),
                    path.max(chars(&short_path(&row.place.path))),
                ),
                Item::Declaration(row) => (
                    line.max(chars(&row.text) + row.container.as_deref().map_or(0, chars) + 24),
                    path,
                ),
            })
    }

    fn render_header(&self, cx: &App) -> Div {
        let colors = cx.theme().colors();
        let frame = h_flex()
            .flex_none()
            .h(rems_from_px(HEADER_HEIGHT))
            .px(rems_from_px(12_f32))
            .gap(rems_from_px(8_f32))
            .border_b_1()
            .border_color(colors.border_variant);
        let bold = |text: String| {
            Label::new(text)
                .size(LabelSize::Small)
                .weight(FontWeight::BOLD)
                .single_line()
        };
        let Mode::Usages(head) = &self.mode else {
            return frame
                .justify_center()
                .child(bold("Choose Declaration".to_owned()));
        };
        let status = (!self.items.is_empty()).then(|| {
            let incomplete = self.more.is_some() || self.timed_out;
            status_text(self.items.len(), incomplete)
        });
        frame
            .child(div().flex_none().child(bold(head.bold.clone())))
            .child(
                div().flex_1().min_w_0().child(
                    Label::new(head.muted.clone())
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .truncate(),
                ),
            )
            .children(self.loading.then(|| Spinner::new(IconSize::Small)))
            .children(status.map(|text| {
                Label::new(text)
                    .size(LabelSize::Small)
                    .color(Color::Muted)
                    .single_line()
            }))
    }

    fn render_footer(&self, cx: &App) -> Option<Div> {
        if !matches!(self.mode, Mode::Usages(_)) {
            return None;
        }
        let path = self.items.get(self.selected)?.place().path.clone();
        Some(
            div()
                .flex_none()
                .px(rems_from_px(12_f32))
                .py(rems_from_px(4_f32))
                .border_t_1()
                .border_color(cx.theme().colors().border_variant)
                .child(
                    Label::new(path)
                        .size(LabelSize::Custom(rems_from_px(10_f32)))
                        .color(Color::Muted)
                        .truncate(),
                ),
        )
    }

    /// The small box with the typed text, over the header's lower edge.
    fn render_typed(&self, cx: &App) -> Option<Div> {
        if self.typed.is_empty() {
            return None;
        }
        let colors = cx.theme().colors();
        Some(
            h_flex()
                .absolute()
                .top(rems_from_px(HEADER_HEIGHT - 8.))
                .left(rems_from_px(8_f32))
                .h(rems_from_px(20_f32))
                .px(rems_from_px(6_f32))
                .gap(rems_from_px(4_f32))
                .rounded(rems_from_px(4_f32))
                .border_1()
                .border_color(colors.border)
                .bg(colors.editor_background)
                .child(
                    Icon::new(IconName::MagnifyingGlass)
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                )
                .child(Label::new(self.typed.clone()).size(LabelSize::Small)),
        )
    }

    fn render_line(
        &self,
        index: usize,
        line: &Line,
        look: &RowLook,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = index == self.selected;
        let row = match line {
            Line::Item(at) => match self.items.get(*at) {
                Some(Item::Usage(row)) => usage_row(row, look, selected, cx),
                Some(Item::Declaration(row)) => declaration_row(row, look, selected, cx),
                None => div(),
            },
            Line::More => note_row(MORE_USAGES, true, selected, cx),
            Line::Note(text) => note_row(text, false, false, cx),
        };
        let pickable = !matches!(line, Line::Note(_));
        div()
            .id(("usage-row", index))
            .w_full()
            .px(rems_from_px(4_f32))
            .when(pickable, |wrapper| {
                wrapper
                    .on_mouse_move(cx.listener(move |this, _, _, cx| {
                        if this.selected != index {
                            this.select(index, cx);
                        }
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| this.pick(index, window, cx)))
            })
            .child(row)
            .into_any_element()
    }

    fn render_list(&self, look: Rc<(String, f32)>, cx: &mut Context<Self>) -> AnyElement {
        let count = self.lines().len();
        let shown = count.min(MAX_ROWS) as f32;
        uniform_list(
            "usage-rows",
            count,
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                let lines = this.lines();
                let look = RowLook {
                    typed: &look.0,
                    path_px: look.1,
                };
                range
                    .filter_map(|index| Some((index, lines.get(index)?)))
                    .map(|(index, line)| this.render_line(index, line, &look, cx))
                    .collect()
            }),
        )
        .track_scroll(&self.scroll)
        .h(rems_from_px(ROW_HEIGHT * shown))
        .into_any_element()
    }
}

impl EventEmitter<DismissEvent> for UsagesPopup {}

impl Focusable for UsagesPopup {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for UsagesPopup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (line_chars, path_chars) = self.widest();
        let path_px = path_column_px(path_chars);
        let room = f32::from(window.viewport_size().width) - 16.;
        let width = px(popup_width(line_chars, path_px).min(room));
        let look = Rc::new((self.typed.clone(), path_px));
        let border = cx.theme().colors().border;
        v_flex()
            .key_context("Dialog")
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::on_key))
            .relative()
            .w(width)
            .overflow_hidden()
            .elevation_3(cx)
            .rounded(rems_from_px(10_f32))
            .border_color(border)
            .child(self.render_header(cx))
            .child(
                div()
                    .py(rems_from_px(4_f32))
                    .child(self.render_list(look, cx)),
            )
            .children(self.render_footer(cx))
            .children(self.render_typed(cx))
    }
}

#[cfg(test)]
#[path = "usages_popup_tests.rs"]
mod tests;
