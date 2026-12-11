//! The items of the Progress layout's `list`: only the items in view are built, and in a row only
//! the stage cells in view. A section's box is drawn in parts, one per item, with the same edges
//! as one box. The stage parts of a section track one scroll handle, so they scroll sideways
//! together. Split from `progress_board.rs`, which holds the entity.

use std::rc::Rc;

use gpui::ScrollHandle;
use natamux_proto::tasks::task::Task;
use ui::prelude::*;

use super::cells::hidden_cells;
use super::{
    HEAD_HEIGHT, NEXT_WIDTH, ProgressBoard, STAGE_WIDTH, TASK_WIDTH, fixed_head, section_title,
};
use crate::stages::progress_board_rules::{BoardItem, Section, StageColumn, cell_range};

impl ProgressBoard {
    /// Item `index` of the list, built when the list shows it.
    pub(super) fn item(&mut self, index: usize, window: &Window, cx: &Context<Self>) -> AnyElement {
        self.built.set(self.built.get() + 1);
        let Some(item) = self.items.get(index).copied() else {
            return div().into_any_element();
        };
        let next = self.items.get(index + 1).copied();
        // The top padding and the gap between the alert and the boxes were 16 px each.
        let top = matches!(item, BoardItem::Alert | BoardItem::Title(_));
        let place = v_flex()
            .w_full()
            .px_4()
            .when(top, |place| place.pt_4())
            .when(next.is_none(), |place| place.pb_4());
        if item == BoardItem::Alert {
            let alert = self.failed.as_deref().map(|text| self.alert(text, cx));
            return place.children(alert).into_any_element();
        }
        let Some(part) = self.part(item, window, cx) else {
            return place.into_any_element();
        };
        let opens = matches!(item, BoardItem::Title(_));
        let closes = !next.is_some_and(BoardItem::in_box);
        let colors = cx.theme().colors();
        let boxed = v_flex()
            .overflow_hidden()
            .border_l_1()
            .border_r_1()
            .when(opens, |boxed| boxed.border_t_1().rounded_t_md())
            .when(closes, |boxed| boxed.border_b_1().rounded_b_md())
            .border_color(colors.border)
            .bg(colors.surface_background)
            .child(part);
        place.child(boxed).into_any_element()
    }

    /// What a section item holds inside its box.
    fn part(&mut self, item: BoardItem, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let sections = Rc::clone(&self.shown);
        let part = match item {
            BoardItem::Alert => return None,
            BoardItem::Title(at) => section_title(&sections.get(at)?.0).into_any_element(),
            BoardItem::Head(at) => {
                let (section, columns) = sections.get(at)?;
                self.head(section, columns, window, cx)
            }
            BoardItem::Row(at, row) => {
                let (section, columns) = sections.get(at)?;
                let task = section.row(row)?;
                self.row(section, columns.len(), task, window, cx)
            }
            BoardItem::Disclosure(at) => {
                let (section, _) = sections.get(at)?;
                self.disclosure(section, cx).into_any_element()
            }
        };
        Some(part)
    }

    /// The sideways scroll of a section, and how far it is scrolled.
    pub(super) fn scroll_of(&mut self, key: &str) -> (ScrollHandle, f32) {
        let handle = self.scrolls.entry(key.to_owned()).or_default().clone();
        let scrolled = -f32::from(handle.offset().x);
        (handle, scrolled)
    }

    fn head(
        &mut self,
        section: &Section,
        columns: &[StageColumn],
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let border = cx.theme().colors().border_variant;
        let (scroll, scrolled) = self.scroll_of(&section.key);
        // The stage part is never wider than the window.
        let view = f32::from(window.viewport_size().width);
        let shown = cell_range(columns.len(), STAGE_WIDTH, scrolled, view);
        let after = columns.len().saturating_sub(shown.end);
        let heads = columns.get(shown.clone()).unwrap_or_default();
        let middle = h_flex()
            .h(px(HEAD_HEIGHT))
            .border_b_1()
            .border_color(border)
            .when(shown.start > 0, |head| {
                head.child(hidden_cells(shown.start))
            })
            .children(heads.iter().map(|column| self.column_head(column, cx)))
            .when(after > 0, |head| head.child(hidden_cells(after)));
        let id = SharedString::from(format!("progress-scroll-{}", section.key));
        three_parts(
            (id, &scroll, columns.len()),
            fixed_head("Task", false, border),
            middle,
            fixed_head("Next", true, border),
        )
    }

    fn row(
        &mut self,
        section: &Section,
        columns: usize,
        task: &Task,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let (scroll, scrolled) = self.scroll_of(&section.key);
        let view = f32::from(window.viewport_size().width);
        let id = SharedString::from(format!("progress-scroll-{}-{}", section.key, task.id));
        three_parts(
            (id, &scroll, columns),
            self.task_cell(task, self.now, cx),
            self.stage_cells(task, &section.steps, (scrolled, view), cx),
            self.next_cell(task, self.now, cx),
        )
    }
}

/// The fixed Task part, the stage part that scrolls sideways, and the fixed Next part.
fn three_parts(
    (id, scroll, columns): (SharedString, &ScrollHandle, usize),
    task: impl IntoElement,
    stages: impl IntoElement,
    next: impl IntoElement,
) -> AnyElement {
    let stages = v_flex()
        .w_full()
        .min_w(px(columns as f32 * STAGE_WIDTH))
        .child(stages);
    h_flex()
        .items_start()
        .child(v_flex().flex_none().w(px(TASK_WIDTH)).child(task))
        .child(
            div()
                .id(id)
                .flex_1()
                .min_w_0()
                .overflow_x_scroll()
                .track_scroll(scroll)
                .child(stages),
        )
        .child(v_flex().flex_none().w(px(NEXT_WIDTH)).child(next))
        .into_any_element()
}
