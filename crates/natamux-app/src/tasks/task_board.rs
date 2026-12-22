//! The task board (`features/tasks/TaskBoard.tsx`, ui-spec 4.26): one column per state, the
//! states that need the user first. Empty columns fold until opened, done and cancelled show
//! only with Show finished, and their columns can delete all their tasks. Those two draw their
//! newest cards first (`task_board_cap.rs`).

use std::sync::Arc;

use gpui::{ClickEvent, Entity, FocusHandle, Focusable, FontWeight, KeyContext, ScrollHandle};
use natamux_proto::tasks::task::{Task, TaskState};
use ui::{Tooltip, prelude::*};

use super::pull_request_need::attention_state;
use super::table_rules::{Step, pull_request_number, step};
use super::task_rules::{stage_label, state_label};
use super::task_table_cells::{RowData, diff_label, quiet_chip};
use super::task_time::{AgeStyle, format_age, format_exact};
use super::task_view_rules::{BoardFolds, board_states, task_count};
use crate::app::dashboard::Dashboard;
use crate::app::shortcuts::{OpenSelected, SelectFirst, SelectLast, SelectNext, SelectPrevious};
use crate::components::agent_badge::agent_name;
use crate::components::chips::CountBadge;
use crate::components::colors::state_colors;
use crate::components::empty_state::EmptyState;

const COLUMN_WIDTH: f32 = 272.;

#[path = "task_board_cap.rs"]
mod cap;
use cap::CardLimits;

#[path = "task_board_columns.rs"]
mod columns;
use columns::Column;

pub struct TaskBoard {
    dashboard: Entity<Dashboard>,
    /// In the order to show, filtered; the task view holds the order still.
    rows: Vec<Arc<Task>>,
    folds: BoardFolds,
    /// The cards Done and Cancelled draw.
    limits: CardLimits,
    /// What each unfolded column draws, set on every draw.
    columns: Vec<(TaskState, Column)>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    /// A card drawn with the hover look whatever the pointer does: the `board-hover-card` shot.
    hover_shown: Option<String>,
    #[cfg(test)]
    pub draws: usize,
    /// Times a column measured its cards again.
    #[cfg(test)]
    pub measures: usize,
    /// Cards the lists built, to see that off-screen cards are not.
    #[cfg(test)]
    pub built: std::cell::Cell<usize>,
}

impl Focusable for TaskBoard {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TaskBoard {
    pub fn new(dashboard: Entity<Dashboard>, cx: &mut Context<Self>) -> Self {
        TaskBoard {
            dashboard,
            rows: Vec::new(),
            folds: BoardFolds::default(),
            limits: CardLimits::default(),
            columns: Vec::new(),
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            hover_shown: None,
            #[cfg(test)]
            draws: 0,
            #[cfg(test)]
            built: std::cell::Cell::new(0),
            #[cfg(test)]
            measures: 0,
        }
    }

    /// The first card that the board shows, for the hover shot.
    pub fn first_card(&self, cx: &App) -> Option<String> {
        self.shown(cx).first().map(|task| task.id.clone())
    }

    pub fn show_hover(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.hover_shown = id;
        cx.notify();
    }

    /// False: the rows are the ones shown, so nothing draws.
    pub fn set_rows(&mut self, rows: Vec<Arc<Task>>, cx: &mut Context<Self>) -> bool {
        if self.rows == rows {
            return false;
        }
        self.rows = rows;
        self.mark_dirty();
        cx.notify();
        true
    }

    /// The dashboard data a card shows changed (diff stats, waits, activity): draw and measure
    /// the cards again.
    pub fn data_changed(&mut self, cx: &mut Context<Self>) {
        self.mark_dirty();
        cx.notify();
    }

    /// A dashboard change the board shows. `cards`: a part a card reads changed. A moved
    /// selection alone changes no card's height, so it draws without a new measure.
    pub fn changed(&mut self, cards: bool, cx: &mut Context<Self>) {
        if cards {
            self.mark_dirty();
        }
        cx.notify();
    }

    fn fold(&mut self, state: TaskState, fold: bool, cx: &mut Context<Self>) {
        self.folds.set(state, fold);
        self.mark_dirty();
        cx.notify();
    }

    /// "Show N more" under a capped column.
    fn more(&mut self, state: TaskState, cx: &mut Context<Self>) {
        self.limits.show_more(state);
        self.mark_dirty();
        cx.notify();
    }

    /// The cards in reading order: column by column, top to bottom.
    fn shown(&self, cx: &App) -> Vec<Arc<Task>> {
        let dashboard = self.dashboard.read(cx);
        let states = board_states(dashboard.state_filter, dashboard.view().show_finished);
        let mut shown = Vec::new();
        for state in states {
            let column: Vec<&Arc<Task>> = self
                .rows
                .iter()
                .filter(|task| task.state == state)
                .collect();
            let drawn = self.limits.drawn(state, &column);
            for (task, drawn) in column.into_iter().zip(drawn) {
                if drawn {
                    shown.push(Arc::clone(task));
                }
            }
        }
        shown
    }

    fn move_by(&mut self, to: Step, cx: &mut Context<Self>) {
        let shown = self.shown(cx);
        let selected = self.dashboard.read(cx).selected.clone();
        let current = shown
            .iter()
            .position(|task| Some(&task.id) == selected.as_ref());
        if let Some(task) = step(shown.len(), current, to).and_then(|index| shown.get(index)) {
            let id = task.id.clone();
            self.reveal(&id);
            self.dashboard
                .update(cx, |dashboard, cx| dashboard.select(Some(id), cx));
        }
    }

    fn open_selected(&mut self, _: &OpenSelected, _: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.dashboard.read(cx).selected.clone() else {
            return;
        };
        if self.rows.iter().any(|task| task.id == id) {
            self.dashboard
                .update(cx, |dashboard, cx| dashboard.open(&id, cx));
        }
    }

    fn click(&mut self, id: &str, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let id = id.to_string();
        self.dashboard.update(cx, |dashboard, cx| {
            if event.click_count() > 1 {
                dashboard.open(&id, cx);
            } else {
                dashboard.choose(&id, cx);
            }
        });
    }

    fn render_card(
        &self,
        index: usize,
        row: &RowData,
        selected: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let colors = cx.theme().colors();
        let task = &row.task;
        let id = task.id.clone();
        let urgent = attention_state(task);
        // The hover border is the web's line-strong (`border`).
        let border = if selected {
            colors.border_focused
        } else if self.hover_shown.as_ref() == Some(&task.id) {
            colors.border
        } else {
            colors.border_variant
        };
        let meta = card_meta(row);
        v_flex()
            .id(("board-card", index))
            .flex_none()
            .w_full()
            .gap(rems_from_px(6.0_f32))
            .px(rems_from_px(12.0_f32))
            .py(rems_from_px(10.0_f32))
            .rounded_md()
            .bg(colors.surface_background)
            .border_1()
            .border_color(border)
            .when(!selected, |card| {
                card.hover(|card| card.border_color(colors.border))
            })
            // A card that needs the user is tinted on its left edge: look here first.
            .when_some(urgent, |card, state| {
                card.relative().child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(rems_from_px(2.0_f32))
                        .rounded_l(px(8.))
                        .bg(state_colors(state, cx).fg),
                )
            })
            .cursor_pointer()
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.click(&id, event, window, cx)
            }))
            .child(card_top(row, cx))
            .child(
                Label::new(task.title.clone())
                    .weight(FontWeight::NORMAL)
                    .line_clamp(2),
            )
            .when(!meta.is_empty(), |card| {
                card.child(h_flex().flex_wrap().gap_x_3().children(meta))
            })
    }

    fn render_folded(
        &self,
        index: usize,
        state: TaskState,
        count: usize,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let colors = cx.theme().colors();
        let label = state_label(state);
        // gpui has no vertical text, so the folded column names its state in the tooltip.
        v_flex()
            .id(("board-folded", index))
            .flex_none()
            .w(rems_from_px(40.0_f32))
            .items_center()
            .gap_2()
            .py_3()
            .rounded_md()
            .bg(colors.surface_background.opacity(0.6))
            .cursor_pointer()
            .hover(|column| column.bg(colors.ghost_element_hover))
            .tooltip(Tooltip::text(format!(
                "Expand {label}, {}",
                task_count(count)
            )))
            .on_click(cx.listener(move |this, _, _, cx| this.fold(state, false, cx)))
            .child(
                div()
                    .size(rems_from_px(6.0_f32))
                    .rounded_full()
                    .bg(state_colors(state, cx).fg),
            )
            .child(CountBadge::new(count))
    }
}

/// Line 1 of a card: id, the quiet chip, and the age on the right.
fn card_top(row: &RowData, cx: &App) -> impl IntoElement + use<> {
    let task = &row.task;
    let age = format_age(&task.updated_at, row.now, AgeStyle::Short, 0);
    h_flex()
        .gap_2()
        .child(
            Label::new(task.id.clone())
                .size(LabelSize::Small)
                .color(Color::Muted)
                .buffer_font(cx),
        )
        .when(row.quiet, |line| line.child(quiet_chip(cx)))
        .child(
            div()
                .id("age")
                .ml_auto()
                .child(Label::new(age).size(LabelSize::Small).color(Color::Muted))
                .tooltip(Tooltip::text(format_exact(&task.updated_at, 0))),
        )
}

/// Line 3 of a card: stage, agent, `+12 −3`, PR number and what it waits for.
fn card_meta(row: &RowData) -> Vec<AnyElement> {
    let task = &row.task;
    let text = |text: String| {
        Label::new(text)
            .size(LabelSize::Small)
            .color(Color::Muted)
            .into_any_element()
    };
    let meta = [
        stage_label(task).map(text),
        task.agent
            .as_deref()
            .map(|agent| agent_name(agent, LabelSize::Small).into_any_element()),
        diff_label(row.stat.as_ref()),
        task.pr.as_deref().map(|url| text(pull_request_number(url))),
        (!row.waits.is_empty()).then(|| text(format!("waits for {}", row.waits))),
    ];
    meta.into_iter().flatten().collect()
}

impl Render for TaskBoard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.draws += 1;
        }
        let states = {
            let dashboard = self.dashboard.read(cx);
            board_states(dashboard.state_filter, dashboard.view().show_finished)
        };
        let columns_count = states.len();
        let mut columns: Vec<AnyElement> = Vec::new();
        for (index, state) in states.into_iter().enumerate() {
            columns.push(self.render_state(index, state, columns_count, cx));
        }
        let mut context = KeyContext::default();
        context.add("NatamuxList");
        context.add("not_editing");
        h_flex()
            .id("task-board-columns")
            .key_context(context)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.move_by(Step::Next, cx)))
            .on_action(
                cx.listener(|this, _: &SelectPrevious, _, cx| this.move_by(Step::Previous, cx)),
            )
            .on_action(cx.listener(|this, _: &SelectFirst, _, cx| this.move_by(Step::First, cx)))
            .on_action(cx.listener(|this, _: &SelectLast, _, cx| this.move_by(Step::Last, cx)))
            .on_action(cx.listener(Self::open_selected))
            .size_full()
            .items_start()
            .gap_3()
            .px_4()
            .pb_4()
            .overflow_x_scroll()
            .track_scroll(&self.scroll)
            .when(columns_count == 0, |board| {
                board.child(
                    EmptyState::new("board-no-columns", "list-todo", "No columns to show")
                        .body("Pick a state, or turn on Show finished."),
                )
            })
            .children(columns)
    }
}

#[cfg(test)]
#[path = "task_board_tests.rs"]
mod tests;
