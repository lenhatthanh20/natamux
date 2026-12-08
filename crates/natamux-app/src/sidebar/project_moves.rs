//! Reordering the projects of the sidebar: drag a project header onto another one, or use Move
//! up and Move down in the project menu. The order is the daemon's (`PUT /repos/order`).

use gpui::DragMoveEvent;
use natamux_proto::projects::repo::Repo;
use ui::prelude::*;

use super::workspace_tree::WorkspaceTree;
use crate::stages::editor_moves::Side;

/// The id of the project being dragged.
#[derive(Clone, Debug)]
pub(super) struct DraggedProject(pub(super) String);

/// What follows the pointer while a project is dragged: its name as the header shows it.
pub(super) struct ProjectGhost(pub(super) SharedString);

impl Render for ProjectGhost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        div()
            .px_2()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(colors.border)
            .bg(colors.elevated_surface_background)
            .child(Label::new(self.0.clone()).size(LabelSize::Small))
    }
}

/// `ids` with `from` put before or after `target`. Unchanged when either is unknown or they are
/// the same.
pub fn drop_project(ids: &[String], from: &str, target: &str, side: Side) -> Vec<String> {
    let mut out = ids.to_vec();
    if from == target {
        return out;
    }
    let Some(at) = out.iter().position(|id| id == from) else {
        return out;
    };
    let moving = out.remove(at);
    let Some(to) = out.iter().position(|id| id == target) else {
        return ids.to_vec();
    };
    let to = if side == Side::Before { to } else { to + 1 };
    out.insert(to, moving);
    out
}

/// `ids` with `id` one place up or down. Unchanged at the ends.
pub fn move_project(ids: &[String], id: &str, up: bool) -> Vec<String> {
    let mut out = ids.to_vec();
    let Some(at) = out.iter().position(|each| each == id) else {
        return out;
    };
    let to = if up { at.checked_sub(1) } else { Some(at + 1) };
    if let Some(to) = to.filter(|to| *to < out.len()) {
        out.swap(at, to);
    }
    out
}

/// The projects to show after the save of an order failed: `before`, but only while the list
/// still has the order that was `shown` for the save. A list the daemon sent meanwhile is newer
/// than `before`, so it stays.
pub fn after_failed_order(now: Vec<Repo>, before: Vec<Repo>, shown: &[String]) -> Vec<Repo> {
    if now.iter().map(|repo| &repo.id).eq(shown) {
        before
    } else {
        now
    }
}

impl WorkspaceTree {
    /// The stored projects, in their order.
    pub(super) fn repo_ids(&self, cx: &App) -> Vec<String> {
        let data = &self.dashboard.read(cx).data;
        data.repos.iter().map(|repo| repo.id.clone()).collect()
    }

    /// Saves `ids` when it is a new order.
    fn reorder(&mut self, ids: Vec<String>, cx: &mut Context<Self>) {
        if ids != self.repo_ids(cx) {
            self.dashboard.update(cx, |dashboard, cx| {
                dashboard.reorder_repos(ids, cx).detach()
            });
        }
    }

    pub(super) fn move_project_by(&mut self, id: &str, up: bool, cx: &mut Context<Self>) {
        let ids = move_project(&self.repo_ids(cx), id, up);
        self.reorder(ids, cx);
    }

    /// Tracks which half of the header `id` the dragged project is over, for the drop line.
    pub(super) fn project_drag_over(
        &mut self,
        id: &str,
        event: &DragMoveEvent<DraggedProject>,
        cx: &mut Context<Self>,
    ) {
        let dragged = &event.drag(cx).0;
        let hovered = event.bounds.contains(&event.event.position);
        if hovered && dragged != id {
            let side = if event.event.position.y < event.bounds.center().y {
                Side::Before
            } else {
                Side::After
            };
            let next = Some((id.to_owned(), side));
            if self.project_target != next {
                self.project_target = next;
                cx.notify();
            }
        } else if self
            .project_target
            .as_ref()
            .is_some_and(|(target, _)| target == id)
        {
            self.project_target = None;
            cx.notify();
        }
    }

    pub(super) fn project_dropped(
        &mut self,
        id: &str,
        dragged: &DraggedProject,
        cx: &mut Context<Self>,
    ) {
        let side = self
            .project_target
            .take()
            .filter(|(target, _)| target == id)
            .map_or(Side::After, |(_, side)| side);
        cx.notify();
        let ids = drop_project(&self.repo_ids(cx), &dragged.0, id, side);
        self.reorder(ids, cx);
    }

    /// The 2 px accent line on the edge of header `id` where the dragged project would land.
    pub(super) fn project_drop_line(&self, id: &str, cx: &App) -> Option<AnyElement> {
        let (_, side) = self
            .project_target
            .as_ref()
            .filter(|(target, _)| target == id)?;
        let line = div()
            .absolute()
            .left(px(4.))
            .right(px(4.))
            .h(rems_from_px(2.0_f32))
            .rounded_full()
            .bg(cx.theme().colors().text_accent);
        Some(
            match side {
                Side::Before => line.top(px(-1.)),
                Side::After => line.bottom(px(-1.)),
            }
            .into_any_element(),
        )
    }
}

#[cfg(test)]
#[path = "project_moves_tests.rs"]
mod tests;
