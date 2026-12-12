//! What a jump needs (T-0434, T-0443): the dashboard to open the file, the task, and the place
//! the jump leaves. Go to Declaration, the usages popup and Choose Declaration share it, so every
//! jump keeps its place for Go Back the same way.

use gpui::{AsyncWindowContext, Entity};
use natamux_proto::workspaces::symbols::SymbolHit;
use ui::prelude::*;

use super::nav_history::{NavHistory, Place};
use crate::app::dashboard::Dashboard;
use crate::app::source::Source;
use crate::components::toast_rules::ToastTone;

pub const WAITING: &str = "Indexing the project, the jump follows when it is done.";

#[derive(Clone)]
pub struct Jumper {
    pub dashboard: Entity<Dashboard>,
    pub task: String,
    pub from: Place,
}

impl Jumper {
    pub fn toast(&self, text: &str, tone: ToastTone, cx: &mut App) {
        self.dashboard
            .update(cx, |dashboard, cx| dashboard.toast(text, tone, None, cx));
    }

    /// Opens the file of `place` with the caret there, the row in the middle of the view.
    pub fn open(&self, place: &Place, cx: &mut App) {
        let (task, at) = (self.task.clone(), (place.row + 1, Some(place.column + 1)));
        self.dashboard.update(cx, |dashboard, cx| {
            dashboard.open_file_at(&task, &place.path, at, cx)
        });
    }

    /// Goes to `place`; Go Back returns to where the jump started.
    pub fn jump_to(&self, place: &Place, cx: &mut App) {
        NavHistory::stacks(cx, &self.task).jumped(self.from.clone());
        self.open(place, cx);
    }

    /// Goes to `hit`.
    pub fn jump(&self, hit: &SymbolHit, cx: &mut App) {
        let place = Place {
            path: hit.path.clone(),
            row: hit.row,
            column: hit.column,
        };
        self.jump_to(&place, cx);
    }

    /// The daemon holds a request while the worktree is indexed; the footer shows how far it is,
    /// so one toast says the jump waits.
    pub async fn say_if_indexing(&self, source: &Source, cx: &mut AsyncWindowContext) {
        let state = source.symbol_state(&self.task).await.ok();
        if state.is_some_and(|state| state.state != "ready") {
            cx.update(|_, cx| self.toast(WAITING, ToastTone::Info, cx))
                .ok();
        }
    }
}
