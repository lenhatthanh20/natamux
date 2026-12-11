//! T-0440: the Rename project dialog saves a new name once, keeps the text on an error, and sends
//! nothing for Esc, an empty name or the same name.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use gpui::{Entity, TestAppContext, VisualTestContext};

use super::{RenameProjectDialog, new_name, open};
use crate::app::dashboard::Dashboard;
use crate::app::fake_daemon;
use crate::app::test_driver::{press, text_of, type_text};
use crate::app::test_views::{self, PROJECT};
use crate::components::dialog::DialogLayer;

fn open_dialog(
    dashboard: &Entity<Dashboard>,
    cx: &mut VisualTestContext,
) -> Entity<RenameProjectDialog> {
    cx.update(|window, cx| {
        let repos = &dashboard.read(cx).data.repos;
        let repo = repos.iter().find(|repo| repo.id == PROJECT).cloned();
        open(dashboard, repo.expect("the project"), window, cx);
    });
    cx.run_until_parked();
    let view = cx.update(|_, cx| DialogLayer::top_view(cx)).expect("open");
    view.downcast::<RenameProjectDialog>()
        .expect("the rename project dialog")
}

fn name(dashboard: &Entity<Dashboard>, cx: &mut VisualTestContext) -> String {
    dashboard.read_with(cx, |dashboard, _| {
        let repos = &dashboard.data.repos;
        let repo = repos.iter().find(|repo| repo.id == PROJECT);
        repo.map(|repo| repo.name.clone()).unwrap_or_default()
    })
}

fn is_open(cx: &mut VisualTestContext) -> bool {
    cx.update(|_, cx| DialogLayer::is_open(cx))
}

#[test]
fn a_name_to_save_is_trimmed_new_and_not_too_long() {
    assert_eq!(new_name("  Shop  ", "natamux").as_deref(), Some("Shop"));
    assert_eq!(new_name("natamux", "natamux"), None);
    assert_eq!(new_name(" natamux ", "natamux"), None);
    assert_eq!(new_name("   ", "natamux"), None);
    assert_eq!(new_name(&"x".repeat(101), "natamux"), None);
    assert!(new_name(&"x".repeat(100), "natamux").is_some());
}

#[gpui::test]
fn opens_with_the_name_and_enter_saves_it(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    let before = name(&dashboard, cx);
    let dialog = open_dialog(&dashboard, cx);
    let field = dialog.read_with(cx, |dialog, _| dialog.name.clone());
    assert_eq!(text_of(&field, cx), before);
    // The name is selected, so typing replaces it.
    type_text(cx, "Shop front");
    press(cx, "enter");
    assert_eq!(name(&dashboard, cx), "Shop front");
    assert!(!is_open(cx));
}

#[gpui::test]
fn esc_an_empty_name_and_the_same_name_send_nothing(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    let before = name(&dashboard, cx);
    open_dialog(&dashboard, cx);
    press(cx, "enter mod-enter");
    assert!(is_open(cx));
    type_text(cx, "   ");
    press(cx, "enter");
    assert!(is_open(cx));
    press(cx, "escape");
    assert!(!is_open(cx));
    assert_eq!(name(&dashboard, cx), before);
}

#[gpui::test]
fn an_error_keeps_the_dialog_and_the_text(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    let before = name(&dashboard, cx);
    let dialog = open_dialog(&dashboard, cx);
    type_text(cx, "Shop");
    fake_daemon::shared().fail_next("rename_repo");
    press(cx, "enter");
    assert!(is_open(cx));
    let (busy, field) = dialog.read_with(cx, |dialog, _| (dialog.busy, dialog.name.clone()));
    assert!(!busy);
    assert_eq!(text_of(&field, cx), "Shop");
    assert_eq!(name(&dashboard, cx), before);
    // The next try goes through.
    press(cx, "enter");
    assert_eq!(name(&dashboard, cx), "Shop");
    assert!(!is_open(cx));
}
