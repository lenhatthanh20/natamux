//! The `--shot` states of subtasks and their questions: the parent's Details at the question (as a
//! click on the card's "1 question" gives it), its answer box, and the Details of the subtask.

use gpui::{AsyncApp, WindowHandle};

use super::fake_daemon;
use super::options::Shot;
use super::shots::{SETTLE, details};
use super::window::Root;

/// Tasks of `fake_questions.json`: the parent, and the subtask that asks.
const PARENT: &str = "T-0500";
const ASKING: &str = "T-0503";
const QUESTION: &str = "T-0503/q1";

pub fn is_question_shot(shot: Shot) -> bool {
    matches!(
        shot,
        Shot::SubtaskQuestion | Shot::SubtaskAnswer | Shot::SubtaskDetails
    )
}

/// The fake's data of the shot, before the window watches it.
pub fn prepare(shot: Shot) {
    if is_question_shot(shot) {
        fake_daemon::shared().show_questions();
    }
}

pub async fn run(handle: WindowHandle<Root>, shot: Shot, cx: &mut AsyncApp) {
    let shown = handle.update(cx, |root, _, cx| {
        let dashboard = root.dashboard().clone();
        if shot == Shot::SubtaskDetails {
            details(&dashboard, ASKING, cx);
        } else {
            dashboard.update(cx, |dashboard, cx| dashboard.show_question(PARENT, cx));
        }
    });
    if shown.is_err() || shot != Shot::SubtaskQuestion {
        return;
    }
    cx.background_executor().timer(SETTLE).await;
    handle
        .update(cx, |root, window, cx| {
            let panel = root.details_panel().clone();
            // The click opened the answer box: this shot has it closed.
            panel.update(cx, |panel, cx| {
                panel.toggle_answer(QUESTION.into(), window, cx)
            });
        })
        .ok();
}
