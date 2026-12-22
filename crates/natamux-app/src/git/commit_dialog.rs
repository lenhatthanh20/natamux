//! The dialog of one commit of the History view: its message, files and patch, as `git show`
//! prints them (M493).

use gpui::{DismissEvent, Entity, EventEmitter, FocusHandle, Focusable};
use natamux_client::Answer;
use natamux_proto::workspaces::changes::CommitPatch;
use natamux_proto::workspaces::workspace::GraphCommit;
use ui::prelude::*;

use crate::app::dashboard::Dashboard;
use crate::app::source::reason;
use crate::components::dialog::{DialogFrame, DialogLayer, DialogSize, DialogView};
use crate::components::skeleton::{Loading, SkeletonList};
use crate::text_view::code_view::CodeView;
use crate::text_view::text_box::TextBox;

/// The name the text is coloured by.
const PATCH_NAME: &str = "commit.diff";

pub struct CommitDialog {
    title: SharedString,
    subject: SharedString,
    /// None while read.
    patch: Option<Result<TextBox, SharedString>>,
    truncated: bool,
    focus: FocusHandle,
    _read: gpui::Task<()>,
}

/// Opens the dialog of `commit` and reads its patch.
pub fn open(
    dashboard: &Entity<Dashboard>,
    task_id: &str,
    commit: &GraphCommit,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(source) = dashboard.read(cx).source().cloned() else {
        return;
    };
    let answer = source.commit_patch(task_id, &commit.hash);
    let view = cx.new(|cx| CommitDialog::new(commit, answer, window, cx));
    DialogLayer::open(view, window, cx);
}

impl CommitDialog {
    fn new(
        commit: &GraphCommit,
        answer: Answer<CommitPatch>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let read = cx.spawn_in(window, async move |view, cx| {
            let answer = answer.await;
            view.update_in(cx, |view, window, cx| {
                view.patch = Some(match answer {
                    Ok(shown) => {
                        view.truncated = shown.truncated;
                        let text = CodeView::new(PATCH_NAME, &shown.patch, false, window, cx);
                        let text = text.text_box();
                        text.set_read_only(true, cx);
                        // The keys scroll and copy the text at once.
                        window.focus(&text.focus_handle(cx), cx);
                        Ok(text)
                    }
                    Err(error) => Err(reason(&error).into()),
                });
                cx.notify();
            })
            .ok();
        });
        let hash: String = commit.hash.chars().take(7).collect();
        CommitDialog {
            title: format!("Commit {hash}").into(),
            subject: commit.subject.clone().into(),
            patch: None,
            truncated: false,
            focus: cx.focus_handle(),
            _read: read,
        }
    }
}

impl EventEmitter<DismissEvent> for CommitDialog {}

impl Focusable for CommitDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl DialogView for CommitDialog {
    fn size(&self) -> DialogSize {
        DialogSize::Fill
    }

    fn tab_ring(&self, cx: &App) -> Vec<FocusHandle> {
        match &self.patch {
            Some(Ok(text)) => vec![text.focus_handle(cx)],
            _ => vec![self.focus.clone()],
        }
    }

    fn submit(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }
}

impl Render for CommitDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let loading = Loading::new("commit-loading", true, SkeletonList::new(8, 28.));
        let body = match &self.patch {
            None => loading.into_any_element(),
            Some(Ok(text)) => text.clone().into_any_element(),
            Some(Err(message)) => Label::new(message.clone())
                .color(Color::Error)
                .into_any_element(),
        };
        let cut = self.truncated.then(|| {
            Label::new("Only the first 1 MB is shown.")
                .size(LabelSize::Small)
                .color(Color::Muted)
        });
        let on_close = cx.listener(|_, _, _, cx| cx.emit(DismissEvent));
        let frame = DialogFrame::new(self.title.clone(), on_close)
            .fill()
            .intro(self.subject.clone())
            .when_some(cut, |frame, cut| frame.header_end(cut))
            .child(div().size_full().min_w_0().min_h_0().p_3().child(body));
        div()
            .key_context("Dialog")
            .track_focus(&self.focus)
            .size_full()
            .child(frame)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use futures::executor::block_on;
    use gpui::TestAppContext;

    use super::*;
    use crate::app::test_views::{Opener, init_app};

    #[gpui::test]
    fn shows_what_the_commit_changed(cx: &mut TestAppContext) {
        let (_, dashboard, cx) = init_app(cx, |_, _, cx| cx.new(Opener::new));
        let source = dashboard.read_with(cx, |dashboard, _| dashboard.source().cloned());
        let graph = block_on(source.unwrap().read_graph("T-0143", false));
        let commit = graph.unwrap().commits.pop().unwrap();
        cx.update(|window, cx| open(&dashboard, "T-0143", &commit, window, cx));
        cx.run_until_parked();
        let dialog = cx.update(|_, cx| DialogLayer::top_view(cx)).unwrap();
        let dialog = dialog.downcast::<CommitDialog>().ok().unwrap();
        let text = dialog.read_with(cx, |dialog, cx| match &dialog.patch {
            Some(Ok(text)) => text.text(cx),
            _ => String::new(),
        });
        assert!(text.contains(&commit.subject), "{text}");
        assert!(text.contains("+new"), "{text}");
    }
}
