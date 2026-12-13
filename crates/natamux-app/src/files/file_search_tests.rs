//! Find in Files and Replace in Files on the fake daemon (T-0432): a late answer is dropped, a
//! bad regex sends nothing, the state stays for the task, the history keeps the terms, and
//! Replace All asks first. The dialog layer is not drawn here, so only the flow is checked.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use gpui::{Entity, TestAppContext, VisualTestContext};
use natamux_proto::workspaces::search::{FileMatches, LineMatch, SearchAnswer, SearchQuery};

use super::*;
use crate::app::dashboard::DashboardChange;
use crate::app::source::Source;
use crate::app::test_views::{self, Counted};
use crate::components::confirm::ConfirmDialog;

const TASK: &str = "T-0137";

fn setup(cx: &mut TestAppContext) -> (Entity<Dashboard>, &mut VisualTestContext) {
    test_views::init(cx);
    let source = Arc::new(Source::FakeDaemon);
    let dashboard = cx.new(|cx| Dashboard::new(Ok(source), Default::default(), cx));
    cx.run_until_parked();
    let (_root, cx) = cx.add_window_view(|_, cx| {
        DialogLayer::init(cx);
        Counted { draws: 0 }
    });
    (dashboard, cx)
}

fn open(
    dashboard: &Entity<Dashboard>,
    mode: SearchMode,
    term: Option<&str>,
    cx: &mut VisualTestContext,
) -> Entity<FileSearch> {
    let term = term.map(str::to_owned);
    cx.update(|window, cx| open_file_search(dashboard, TASK, mode, None, term, window, cx));
    cx.update(|_, cx| memory(cx).open.as_ref().and_then(WeakEntity::upgrade))
        .expect("the dialog")
}

fn query(term: &str) -> SearchQuery {
    SearchQuery {
        term: term.to_owned(),
        ..SearchQuery::default()
    }
}

/// One file with one line of two matches.
fn answer_with(path: &str) -> SearchAnswer {
    SearchAnswer {
        files: vec![FileMatches {
            path: path.to_owned(),
            version: "v1".to_owned(),
            matches: vec![LineMatch {
                line: 3,
                column: 5,
                start: 40,
                end: 43,
                line_start: 36,
                line_text: "let foo = foo;".to_owned(),
                ranges: vec![(4, 7), (10, 13)],
                starts: vec![40, 46],
            }],
            match_count: 2,
        }],
        match_count: 2,
        file_count: 1,
        truncated: None,
    }
}

#[gpui::test]
fn a_late_answer_of_an_older_search_is_dropped(cx: &mut TestAppContext) {
    let (dashboard, cx) = setup(cx);
    let search = open(&dashboard, SearchMode::Find, None, cx);
    search.update(cx, |search, cx| {
        search.request = 2;
        search.got(1, query("old"), Some(answer_with("old.rs")), cx);
        assert!(search.answer.is_none());
        search.got(2, query("new"), Some(answer_with("new.rs")), cx);
        let path = search
            .answer
            .as_ref()
            .map(|answer| answer.files[0].path.clone());
        assert_eq!(path.as_deref(), Some("new.rs"));
        assert_eq!(search.rows.len(), 2);
    });
}

#[gpui::test]
fn a_bad_regex_sends_no_request(cx: &mut TestAppContext) {
    let (dashboard, cx) = setup(cx);
    let search = open(&dashboard, SearchMode::Find, None, cx);
    search.update_in(cx, |search, window, cx| {
        search.options.regex = true;
        search.field.set_text("(", window, cx);
        search.run_search(cx);
        assert!(search.invalid);
        assert!(!search.searching);
        assert!(search._search.is_none());
    });
}

#[gpui::test]
fn the_history_keeps_the_terms_that_ran(cx: &mut TestAppContext) {
    let (dashboard, cx) = setup(cx);
    open(&dashboard, SearchMode::Find, Some("alpha"), cx);
    let history = cx.update(|_, cx| search_history(cx));
    assert_eq!(history, ["alpha"]);
}

#[gpui::test]
fn opening_a_row_closes_the_dialog_and_keeps_the_state(cx: &mut TestAppContext) {
    let (dashboard, cx) = setup(cx);
    let search = open(&dashboard, SearchMode::Find, Some("foo"), cx);
    search.update_in(cx, |search, window, cx| {
        // The fake daemon's own answer to the open comes later, and is dropped.
        search.request += 1;
        let request = search.request;
        search.got(request, query("foo"), Some(answer_with("a.rs")), cx);
        search.open_row(1, window, cx);
    });
    cx.run_until_parked();
    assert!(!cx.update(|_, cx| DialogLayer::is_open(cx)));
    let kept = cx.update(|_, cx| {
        let tasks = &memory(cx).tasks;
        tasks
            .iter()
            .find(|(task, _)| task == TASK)
            .map(|(_, kept)| kept.clone())
    });
    let kept = kept.expect("the state of the task");
    assert_eq!(kept.form.term, "foo");
    assert_eq!(kept.selected, Some(("a.rs".to_owned(), Some(3))));
    let again = open(&dashboard, SearchMode::Find, None, cx);
    let term = cx.update(|_, cx| again.read(cx).field.text(cx));
    assert_eq!(term, "foo");
}

#[gpui::test]
fn replace_all_asks_first_with_the_counts(cx: &mut TestAppContext) {
    let (dashboard, cx) = setup(cx);
    let search = open(&dashboard, SearchMode::Replace, Some("foo"), cx);
    search.update_in(cx, |search, window, cx| {
        // The fake daemon's own answer to the open comes later, and is dropped.
        search.request += 1;
        let request = search.request;
        search.got(request, query("foo"), Some(answer_with("a.rs")), cx);
        search.replace_all(window, cx);
    });
    let top = cx
        .update(|_, cx| DialogLayer::top_view(cx))
        .expect("a dialog");
    let confirm = top
        .downcast::<ConfirmDialog>()
        .unwrap_or_else(|_| panic!("the confirm"));
    confirm.read_with(cx, |confirm, _| {
        assert_eq!(
            confirm.confirm.title.as_ref(),
            "Replace 2 matches in 1 file?"
        );
        assert_eq!(confirm.confirm.confirm_label.as_ref(), "Replace All");
    });
}

/// Review 1: the agents of other tasks write files all the time; only a change of the dialog's
/// own workspace searches again.
#[gpui::test]
fn only_a_change_of_its_own_workspace_searches_again(cx: &mut TestAppContext) {
    let (dashboard, cx) = setup(cx);
    let search = open(&dashboard, SearchMode::Find, Some("foo"), cx);
    let changed = |task: &str, cx: &mut VisualTestContext| {
        let change = DashboardChange::WorkspaceChanged(task.to_owned());
        dashboard.update(cx, |_, cx| cx.emit(change));
        search.read_with(cx, |search, _| search.debounce.is_some())
    };
    // The edit of the open runs its own search first.
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(400));
    cx.run_until_parked();
    assert!(!search.read_with(cx, |search, _| search.debounce.is_some()));
    assert!(
        !changed("T-0001", cx),
        "another task's change waits for no search"
    );
    assert!(
        changed(TASK, cx),
        "its own change searches again after the pause"
    );
}

#[test]
fn the_empty_preview_hint_follows_the_query() {
    use super::super::file_search_preview::idle_text;
    assert_eq!(idle_text(false, false), "Type to search in files.");
    assert_eq!(idle_text(false, true), "No results.");
    assert_eq!(idle_text(true, true), "Searching…");
}
