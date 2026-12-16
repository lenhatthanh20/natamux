//! Line 3 of a closed task card (T-0466): the task's labels on one line, the rest as `+N`. A
//! card without labels has no line 3, so it keeps its height.

use natamux_proto::tasks::task::Task;
use ui::prelude::*;

use super::task_card::CONTENT_INSET;
use super::workspace_tree::WorkspaceTree;
use crate::components::chips::TAG_HEIGHT;
use crate::components::label_fit::{label_row, scale_of};

/// Border and side padding of a card, open or closed: 1 + 9 on the left, 8 + 1 on the right.
pub(super) const CARD_SIDES: f32 = 19.0;
/// The guide in front of a nested card (`under_guide`): 11 px padding and its 1 px line.
pub(super) const GUIDE: f32 = 12.0;
/// The tree's side padding outside its list (`WorkspaceTree::render`).
const TREE_PAD: f32 = 20.0;
/// Room kept free, so rounding never cuts the last tag.
const SLACK: f32 = 2.0;

/// A closed card shows line 3 only when its task has labels.
pub(super) fn has_label_line(task: &Task) -> bool {
    !task.labels.is_empty()
}

/// The room line 3 has for tags, in window px. `list` is the tree list's width; it is 0 before
/// the list's first layout, and then the sidebar's width stands in. `outer` is what the card's
/// parents take beside it, in px at the base rem.
pub(super) fn label_space(list: f32, sidebar: f32, outer: f32, scale: f32) -> f32 {
    let width = if list > 0.0 {
        list
    } else {
        sidebar - TREE_PAD * scale
    };
    (width - (outer + CARD_SIDES + CONTENT_INSET) * scale - SLACK).max(0.0)
}

/// Line 3. The room is worked out when it renders: only then the window's rem size is known.
#[derive(IntoElement)]
pub(super) struct LabelLine {
    task_id: String,
    labels: Vec<String>,
    blurred: bool,
    list: f32,
    sidebar: f32,
    outer: f32,
}

impl RenderOnce for LabelLine {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let available = label_space(self.list, self.sidebar, self.outer, scale_of(window));
        let row = label_row(&self.labels, available, self.blurred, window, cx);
        let id = self.task_id;
        h_flex()
            .debug_selector(move || format!("labels-{id}"))
            .w_full()
            .min_h(rems_from_px(TAG_HEIGHT))
            .pl(rems_from_px(CONTENT_INSET))
            .child(row)
    }
}

impl WorkspaceTree {
    /// Line 3 of a closed card, or None for a task without labels. `outer` as in `label_space`.
    pub(super) fn label_line(
        &self,
        task: &Task,
        blurred: bool,
        outer: f32,
        cx: &App,
    ) -> Option<LabelLine> {
        if !has_label_line(task) {
            return None;
        }
        // Not the list's own width: rows render while the list holds its state borrowed.
        let sidebar = self.dashboard.read(cx).view().sidebar_width;
        Some(LabelLine {
            task_id: task.id.clone(),
            labels: task.labels.clone(),
            blurred,
            list: 0.0,
            sidebar,
            outer,
        })
    }
}

#[cfg(test)]
#[path = "card_labels_tests.rs"]
mod tests;
