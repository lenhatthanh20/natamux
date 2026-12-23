//! The text of the comment box that is not saved (`docs_unsaved.rs`): Edit, Send back and a draft
//! that is sent meanwhile must not lose it.

use super::*;
use crate::git::comment_rules::UNSAVED_REASON;

/// Adds a draft on the first line of `notes.txt`, as another window does, and gives its id.
fn add_draft(docs: &Entity<DocsTab>, body: &str, cx: &mut VisualTestContext) -> String {
    let path = ".natamux-task/notes.txt";
    let added = fake_daemon::shared()
        .add_review_comment(WITH_WORKSPACE, path, CommentSide::New, (1, 1), body.into())
        .unwrap();
    docs.update(cx, |docs, cx| docs.read_comments(cx));
    cx.run_until_parked();
    added.id
}

/// Edit of the draft `id`; the comment box has the focus then.
fn edit(docs: &Entity<DocsTab>, id: &str, cx: &mut VisualTestContext) {
    cx.update(|window, cx| docs.update(cx, |docs, cx| docs.edit_comment(id, window, cx)));
    cx.run_until_parked();
}

fn written(docs: &Entity<DocsTab>, cx: &mut VisualTestContext) -> String {
    comment_box(docs, cx).expect("no comment box").1
}

/// Regression: the daemon sent the text the draft had before, and the box went away.
#[gpui::test]
fn send_back_waits_while_the_box_changes_a_draft(cx: &mut TestAppContext) {
    let (docs, cx) = docs_with(WITH_WORKSPACE, "notes.txt", "one\n", cx);
    let id = add_draft(&docs, "No", cx);
    let clicked = |cx: &mut VisualTestContext| {
        click_on(cx, "docs-send-back");
        cx.run_until_parked();
        let dashboard = docs.read_with(cx, |docs, _| docs.dashboard.clone());
        dashboard.update(cx, |dashboard, _| {
            dashboard.take_panel_request(WITH_WORKSPACE)
        })
    };
    edit(&docs, &id, cx);
    assert_eq!(clicked(cx), Some(PanelRequest::SendBack));
    edit(&docs, &id, cx);
    type_text(cx, "Never");
    cx.run_until_parked();
    assert_eq!(clicked(cx), None);

    cx.update(|window, cx| docs.update(cx, |docs, cx| docs.save_comment(window, cx)));
    cx.run_until_parked();
    assert_eq!(clicked(cx), Some(PanelRequest::SendBack));
}

/// Regression: the box closed with its text when its draft was sent from somewhere else.
#[gpui::test]
fn a_changed_draft_that_is_sent_meanwhile_stays_as_a_new_comment(cx: &mut TestAppContext) {
    let (docs, cx) = docs_with(WITH_WORKSPACE, "notes.txt", "one\n", cx);
    let id = add_draft(&docs, "No", cx);
    edit(&docs, &id, cx);
    type_text(cx, "Never");
    let text = written(&docs, cx);
    fake_daemon::shared()
        .send_review_comments(WITH_WORKSPACE)
        .unwrap();
    docs.update(cx, |docs, cx| docs.read_comments(cx));
    cx.run_until_parked();
    let aim = Aim::Lines {
        name: "notes.txt".to_owned(),
        start: 1,
        end: 1,
    };
    assert_eq!(comment_box(&docs, cx), Some((aim, text.clone())));

    cx.update(|window, cx| docs.update(cx, |docs, cx| docs.save_comment(window, cx)));
    cx.run_until_parked();
    let saved: Vec<(String, CommentState)> =
        comments().into_iter().map(|c| (c.body, c.state)).collect();
    assert_eq!(
        saved,
        [
            ("No".to_owned(), CommentState::Sent),
            (text, CommentState::Draft)
        ]
    );
}

#[gpui::test]
fn a_draft_that_is_sent_or_deleted_with_no_change_in_the_box_closes_it(cx: &mut TestAppContext) {
    let (docs, cx) = docs_with(WITH_WORKSPACE, "notes.txt", "one\n", cx);
    let id = add_draft(&docs, "No", cx);
    edit(&docs, &id, cx);
    let fake = fake_daemon::shared();
    fake.send_review_comments(WITH_WORKSPACE).unwrap();
    docs.update(cx, |docs, cx| docs.read_comments(cx));
    cx.run_until_parked();
    assert_eq!(comment_box(&docs, cx), None);

    let id = add_draft(&docs, "Why", cx);
    edit(&docs, &id, cx);
    fake.delete_review_comment(WITH_WORKSPACE, &id).unwrap();
    docs.update(cx, |docs, cx| docs.read_comments(cx));
    cx.run_until_parked();
    assert_eq!(comment_box(&docs, cx), None);
}

/// Regression: Edit put the text of the draft over a comment that was typed and not added.
#[gpui::test]
fn edit_does_not_replace_a_text_that_is_not_saved(cx: &mut TestAppContext) {
    let (docs, cx) = docs_with(WITH_WORKSPACE, "notes.txt", "one\n", cx);
    let first = add_draft(&docs, "No", cx);
    let second = add_draft(&docs, "Why", cx);
    select(&docs, 0..3, cx);
    press(cx, "mod-shift-a");
    type_text(cx, "A long new comment");
    edit(&docs, &first, cx);
    assert_eq!(written(&docs, cx), "A long new comment");
    let error = docs.read_with(cx, |docs, _| docs.review.error.clone());
    assert_eq!(error.as_deref(), Some(UNSAVED_REASON));

    // A draft with no change in the box gives way to another one; a changed one does not.
    press(cx, "mod-enter");
    edit(&docs, &first, cx);
    edit(&docs, &second, cx);
    assert_eq!(written(&docs, cx), "Why");
    type_text(cx, "Because");
    let changed = written(&docs, cx);
    edit(&docs, &first, cx);
    edit(&docs, &second, cx);
    assert_eq!(written(&docs, cx), changed);
}
