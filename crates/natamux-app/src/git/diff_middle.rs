//! The middle gutter of a side by side diff (T-0448, as PhpStorm draws it): between the two
//! sides, a `>>` on the first row of every change in view, always shown. A click reverts the
//! change, as the old hover arrow did. The rows of both sides line up (empty rows), so the y of a
//! row on either side fits the gutter too.

use gpui::{Pixels, WeakEntity};
use ui::{Tooltip, prelude::*};

use super::super::change_rules::Side;
use super::super::diff_arrows::Arrow;
use super::super::diff_hunk_controls::{REVERT_TIP, buttons_y, top_edge};
use super::super::diff_model::Status;
use super::DiffView;
use super::spans::hunk_span;
use crate::text_view::diff_side::DiffSide;

/// One `IconSize::Small` button with its padding.
const GUTTER_WIDTH: f32 = 24.;

impl DiffView {
    /// The gutter between `left` and `right`, with the `>>` of each change in view.
    pub(super) fn middle_gutter(
        &mut self,
        left: &DiffSide,
        right: &DiffSide,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let spots = self.gutter_spots([right, left], window, cx);
        // A button gone from view (scrolled out, or the hunks changed) is no longer hovered.
        if let Some(hunk) = self.gutter_hovered
            && !spots.iter().any(|(arrow, _, _)| arrow.index == hunk)
        {
            self.gutter_hovered = None;
        }
        let view = cx.weak_entity();
        let colors = cx.theme().colors();
        div()
            .relative()
            .flex_none()
            .w(px(GUTTER_WIDTH))
            .h_full()
            .overflow_hidden()
            .bg(colors.editor_background)
            .border_x_1()
            .border_color(colors.border)
            .children(
                spots.into_iter().map(|(arrow, y, line_height)| {
                    gutter_button(view.clone(), arrow, y, line_height)
                }),
            )
            .into_any_element()
    }

    /// Each change with a row near the view, once: its arrow and the y of its first row (or of
    /// the top row, as `hunk_buttons` places them). The working tree's side first; a deletion
    /// has rows only on the last commit's side.
    fn gutter_spots(
        &self,
        sides: [&DiffSide; 2],
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<(Arrow, Pixels, Pixels)> {
        let mut seen: Vec<usize> = Vec::new();
        let mut spots = Vec::new();
        for side in sides {
            let Some(place) = side.place(window, cx) else {
                continue;
            };
            let near = place.lines_near_view();
            let found = side.rows(cx, |rows| {
                let edge = top_edge(&place, place.pins_header(rows));
                let mut found = Vec::new();
                for at in near.clone() {
                    let Some(line) = rows.lines.get(at) else {
                        continue;
                    };
                    let Some(hunk) = line.hunk.filter(|_| line.status != Status::Unchanged) else {
                        continue;
                    };
                    if seen.contains(&hunk) {
                        continue;
                    }
                    seen.push(hunk);
                    if let Some(span) = hunk_span(&rows.lines, hunk, near.clone()) {
                        found.push((span, edge));
                    }
                }
                found
            });
            for ((first, last, old, row), edge) in found.unwrap_or_default() {
                let Some(y) = buttons_y(&place, (first, last), edge) else {
                    continue;
                };
                let file_side = if old { Side::Old } else { Side::New };
                if let Some(arrow) = self.arrow_at(file_side, row) {
                    spots.push((arrow, y, place.line_height()));
                }
            }
        }
        spots
    }

    /// The pointer went over or off the `>>` of change `hunk`.
    fn hover_gutter(&mut self, hunk: usize, over: bool, cx: &mut Context<Self>) {
        let now = if over {
            Some(hunk)
        } else {
            self.gutter_hovered.filter(|&shown| shown != hunk)
        };
        if self.gutter_hovered != now {
            self.gutter_hovered = now;
            cx.notify();
        }
    }
}

/// The `>>` of the change `arrow` stands for, centred in the gutter on the row at `y`.
fn gutter_button(
    view: WeakEntity<DiffView>,
    arrow: Arrow,
    y: Pixels,
    line_height: Pixels,
) -> AnyElement {
    let hunk = arrow.index;
    let hover = view.clone();
    let button = IconButton::new(("diff-gutter-revert", hunk), IconName::ArrowRight)
        .icon_size(IconSize::Small)
        .icon_color(Color::Muted)
        .disabled(arrow.moving)
        .tooltip(Tooltip::text(REVERT_TIP))
        .on_click(move |_, _, cx| {
            view.update(cx, |view, cx| {
                view.ask_revert(arrow.index, arrow.version, cx)
            })
            .ok();
        });
    div()
        .debug_selector(move || format!("DIFF-GUTTER-REVERT-{hunk}"))
        .id(("diff-gutter", hunk))
        .absolute()
        .top(y)
        .left_0()
        .w_full()
        .h(line_height)
        .flex()
        .items_center()
        .justify_center()
        .on_hover(move |over: &bool, _, cx| {
            hover
                .update(cx, |view, cx| view.hover_gutter(hunk, *over, cx))
                .ok();
        })
        .child(button)
        .into_any_element()
}

#[cfg(test)]
#[path = "diff_middle_tests.rs"]
mod tests;
