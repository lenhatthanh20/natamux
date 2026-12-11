//! The gaps of a collapsed diff (T-0402): each row that stands for hidden unchanged lines says
//! how many they are, and a click shows them. The row is drawn over the side, so it is no part
//! of the text: it cannot be selected, copied or found.

use gpui::{ClickEvent, MouseButton};
use ui::prelude::*;

use super::DiffView;
use crate::git::diff_model::gap_name;
use crate::git::diff_rows::{Block, BlockKind, SideRows};
use crate::text_view::diff_side::{DiffSide, Place};

/// "12 unchanged lines".
pub(in crate::git) fn gap_label(hidden: u32) -> String {
    if hidden == 1 {
        "1 unchanged line".to_owned()
    } else {
        format!("{hidden} unchanged lines")
    }
}

/// The gap rows of a side near the view: each gap's index (counted from the top), its top and
/// the lines it hides. Blocks above the same line lie one under the other.
fn gap_tops(place: &Place, rows: &SideRows) -> Vec<(usize, Pixels, u32)> {
    let near = place.blocks_in_view(rows);
    let is_gap = |block: &&Block| block.kind == BlockKind::Gap;
    let skipped = rows.blocks.get(..near.start).unwrap_or_default();
    let mut gap = skipped.iter().filter(is_gap).count();
    let mut before: Option<(usize, usize)> = None;
    let mut tops = Vec::new();
    for block in rows.blocks.get(near).unwrap_or_default() {
        let offset = match before {
            Some((line, rows)) if line == block.line => rows,
            _ => 0,
        };
        before = Some((block.line, offset + block.rows));
        if is_gap(&block) {
            if let Some(hidden) = rows.gaps.get(gap) {
                tops.push((gap, place.block_top(block.line, offset), *hidden));
            }
            gap += 1;
        }
    }
    tops
}

impl DiffView {
    /// The gap rows of side `index` that are in view, over its text right of the gutter.
    pub(super) fn gap_elements(
        &self,
        side: &DiffSide,
        index: usize,
        place: &Place,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let tops = side
            .rows(cx, |rows| gap_tops(place, rows))
            .unwrap_or_default();
        let line_height = place.line_height();
        let background = cx.theme().colors().editor_background;
        tops.into_iter()
            .filter(|(_, top, _)| *top + line_height > px(0.) && *top < place.size.height)
            .map(|(gap, top, hidden)| {
                div()
                    .id(("diff-gap", index * 100_000 + gap))
                    .absolute()
                    .top(top)
                    .left(place.gutter())
                    .right(place.room)
                    .h(line_height)
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    // The side under it does not take the press.
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(
                        cx.listener(move |view, _: &ClickEvent, _, cx| view.open_gap(gap, cx)),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .px_2()
                            .bg(background)
                            .child(
                                Icon::new(IconName::ChevronUpDown)
                                    .size(IconSize::XSmall)
                                    .color(Color::Muted),
                            )
                            .child(
                                Label::new(gap_label(hidden))
                                    .size(LabelSize::XSmall)
                                    .color(Color::Muted)
                                    .single_line(),
                            ),
                    )
                    .into_any_element()
            })
            .collect()
    }

    /// Shows the lines of gap `gap` (counted from the top; the same on both sides). The working
    /// tree's side names the change after it.
    pub(super) fn open_gap(&mut self, gap: usize, cx: &mut Context<Self>) {
        let Some(sides) = &self.sides else {
            return;
        };
        let change = sides
            .right
            .rows(cx, |rows| rows.change_after_gap(gap))
            .flatten();
        let name = change.and_then(|change| gap_name(&self.hunks, change));
        if let Some(name) = name.filter(|name| !self.opened.contains(name)) {
            self.opened.push(name);
            self.refresh_rows(cx);
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_label_counts_the_hidden_lines() {
        assert_eq!(gap_label(1), "1 unchanged line");
        assert_eq!(gap_label(12), "12 unchanged lines");
    }
}
