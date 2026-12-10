#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cell::Cell;
use std::rc::Rc;

use gpui::{Entity, TestAppContext};

use super::*;

const TASK: &str = "T-0001";
const PATH: &str = "a.ts";

fn draft(text: &str, version: &str) -> Option<FileDraft> {
    Some(FileDraft {
        text: text.to_string(),
        version: version.to_string(),
    })
}

fn type_in(store: &Entity<DraftStore>, draft: Option<FileDraft>, cx: &mut TestAppContext) {
    store.update(cx, |store, cx| store.set_file(TASK, PATH, draft, cx));
}

/// A store and the number of times its observers woke.
fn watched(cx: &mut TestAppContext) -> (Entity<DraftStore>, Rc<Cell<usize>>) {
    let store = cx.new(|_| DraftStore::default());
    let woke = Rc::new(Cell::new(0));
    let count = woke.clone();
    cx.update(|cx| {
        cx.observe(&store, move |_, _| count.set(count.get() + 1))
            .detach()
    });
    (store, woke)
}

#[gpui::test]
fn typing_wakes_the_observers_once_and_the_text_still_lands(cx: &mut TestAppContext) {
    let (store, woke) = watched(cx);
    type_in(&store, draft("a", "v1"), cx);
    assert_eq!(woke.get(), 1, "clean to dirty");
    type_in(&store, draft("ab", "v1"), cx);
    type_in(&store, draft("abc", "v1"), cx);
    assert_eq!(woke.get(), 1, "more keys wake nobody");
    store.read_with(cx, |store, _| {
        assert_eq!(store.file(TASK, PATH), draft("abc", "v1").as_ref());
    });
}

#[gpui::test]
fn typing_back_to_the_disk_text_clears_the_draft_and_wakes(cx: &mut TestAppContext) {
    let (store, woke) = watched(cx);
    type_in(&store, draft("a", "v1"), cx);
    type_in(&store, None, cx);
    assert_eq!(woke.get(), 2, "dirty to clean");
    store.read_with(cx, |store, _| assert!(store.file(TASK, PATH).is_none()));
    type_in(&store, None, cx);
    assert_eq!(woke.get(), 2, "clean stays clean");
}

#[gpui::test]
fn a_new_version_of_a_draft_wakes(cx: &mut TestAppContext) {
    let (store, woke) = watched(cx);
    type_in(&store, draft("a", "v1"), cx);
    type_in(&store, draft("a", "v2"), cx);
    assert_eq!(woke.get(), 2, "the banner depends on the version");
}

#[gpui::test]
fn the_quit_question_lists_a_file_typed_after_the_first_key(cx: &mut TestAppContext) {
    let (store, _) = watched(cx);
    type_in(&store, draft("a", "v1"), cx);
    type_in(&store, draft("ab", "v1"), cx);
    let question = store.read_with(cx, |store, _| store.quit_question());
    assert_eq!(
        question.expect("a question").rows,
        vec!["T-0001 \u{b7} a.ts"]
    );
}

#[gpui::test]
fn unsaved_paths_are_the_files_of_the_task_with_a_draft(cx: &mut TestAppContext) {
    let store = cx.new(|_| DraftStore::default());
    store.update(cx, |store, cx| {
        store.set_file(TASK, "b.ts", draft("x", "1"), cx);
        store.set_file(TASK, "a.ts", draft("y", "1"), cx);
        store.set_file("T-0002", "c.ts", draft("z", "1"), cx);
    });
    let paths = store.read_with(cx, |store, _| store.unsaved_paths(TASK));
    assert_eq!(paths, ["a.ts", "b.ts"]);
}
