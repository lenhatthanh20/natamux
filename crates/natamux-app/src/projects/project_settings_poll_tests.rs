//! The poll of `.natamux.json` while the Settings page is open: a file another client changes
//! reloads a clean draft, and shows the alert over edits; the page's own save does not. Overwrite
//! saves once.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use gpui::{TestAppContext, VisualTestContext};
use serde_json::{Map, Value};

use super::FILE_POLL;
use super::tests::{Open, edit, file, open_settings, send_backs_of};
use crate::app::fake_daemon;
use crate::app::test_driver::press;
use crate::app::test_views::PROJECT;
use crate::components::motion;

/// Another client writes the file: `maxSendBacks` becomes `most`.
fn other_client_sets(most: u64) {
    let (_, mut raw) = file();
    raw.entry("agents")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .unwrap()
        .insert("maxSendBacks".into(), Value::from(most));
    fake_daemon::shared()
        .save_settings(PROJECT, raw, None)
        .unwrap();
}

/// One poll of the file, with the window active.
fn poll_once(cx: &mut VisualTestContext) {
    cx.update(|_, cx| motion::set_active(true, cx));
    cx.executor().advance_clock(FILE_POLL);
    cx.run_until_parked();
}

fn base_version(open: &Open, cx: &mut VisualTestContext) -> Option<String> {
    open.page
        .read_with(cx, |page, _| page.base.as_ref().unwrap().version.clone())
}

#[gpui::test]
fn a_changed_file_reloads_a_clean_draft_by_itself(cx: &mut TestAppContext) {
    let (open, cx) = open_settings(cx);
    other_client_sets(4);
    poll_once(cx);
    let (conflict, dirty, most) = open.page.read_with(cx, |page, cx| {
        let most = page.pipeline().unwrap().read(cx).max_send_backs();
        (page.conflict, page.dirty(cx), most)
    });
    assert!(!conflict);
    assert!(!dirty);
    assert_eq!(most, Some(4));
    assert_eq!(base_version(&open, cx), file().0);
}

#[gpui::test]
fn a_changed_file_keeps_edits_and_shows_the_alert(cx: &mut TestAppContext) {
    let (open, cx) = open_settings(cx);
    let first = base_version(&open, cx);
    edit(&open, 3, cx);
    other_client_sets(4);
    poll_once(cx);
    let (conflict, most) = open.page.read_with(cx, |page, cx| {
        let most = page.pipeline().unwrap().read(cx).max_send_backs();
        (page.conflict, most)
    });
    assert!(conflict);
    assert_eq!(most, Some(3));
    // Save still checks the version first read, so it cannot replace the new file.
    assert_eq!(base_version(&open, cx), first);

    open.page.update(cx, |page, cx| page.reload(cx));
    cx.run_until_parked();
    let (conflict, dirty, most) = open.page.read_with(cx, |page, cx| {
        let most = page.pipeline().unwrap().read(cx).max_send_backs();
        (page.conflict, page.dirty(cx), most)
    });
    assert!(!conflict);
    assert!(!dirty);
    assert_eq!(most, Some(4));
}

#[gpui::test]
fn the_own_save_does_not_show_the_alert(cx: &mut TestAppContext) {
    let (open, cx) = open_settings(cx);
    edit(&open, 3, cx);
    press(cx, "mod-enter");
    poll_once(cx);
    assert!(!open.page.read_with(cx, |page, _| page.conflict));
    assert_eq!(base_version(&open, cx), file().0);
}

/// Review 1: a check sent before a save and answered after it is out of date.
#[gpui::test]
fn a_check_sent_before_a_save_is_dropped(cx: &mut TestAppContext) {
    let (open, cx) = open_settings(cx);
    let saves = open.page.read_with(cx, |page, _| page.saves);
    let before = fake_daemon::shared().load_settings(PROJECT).unwrap();
    edit(&open, 3, cx);
    press(cx, "mod-enter");
    open.page
        .update(cx, |page, cx| page.took_check(&before, saves, cx));
    cx.run_until_parked();
    let (conflict, most) = open.page.read_with(cx, |page, cx| {
        let most = page.pipeline().unwrap().read(cx).max_send_backs();
        (page.conflict, most)
    });
    assert!(!conflict);
    assert_eq!(most, Some(3));
    assert_eq!(base_version(&open, cx), file().0);
}

// T-0421: the second click read the same version as the first, saved after it, and the daemon's
// 409 left the alert up over a file that already held the edits.
#[gpui::test]
fn overwrite_clicked_twice_saves_once(cx: &mut TestAppContext) {
    let (open, cx) = open_settings(cx);
    edit(&open, 3, cx);
    other_client_sets(4);
    poll_once(cx);
    assert!(open.page.read_with(cx, |page, _| page.conflict));
    let before = file().0;

    open.page.update_in(cx, |page, window, cx| {
        page.overwrite(window, cx);
        page.overwrite(window, cx);
    });
    cx.run_until_parked();
    let (version, raw) = file();
    assert_ne!(version, before);
    assert_eq!(send_backs_of(&raw), Some(3));
    let (conflict, saving) = open
        .page
        .read_with(cx, |page, _| (page.conflict, page.saving));
    assert!(!conflict);
    assert!(!saving);
    assert_eq!(base_version(&open, cx), version);
}

// T-0421: a tool that writes the same settings in other bytes is not a change to choose about.
#[gpui::test]
fn the_same_settings_in_other_bytes_show_no_alert(cx: &mut TestAppContext) {
    let (open, cx) = open_settings(cx);
    edit(&open, 3, cx);
    let (_, raw) = file();
    fake_daemon::shared()
        .save_settings(PROJECT, raw, None)
        .unwrap();
    poll_once(cx);
    let (conflict, most) = open.page.read_with(cx, |page, cx| {
        let most = page.pipeline().unwrap().read(cx).max_send_backs();
        (page.conflict, most)
    });
    assert!(!conflict);
    assert_eq!(most, Some(3));
    // Save goes with the version of the file now, so it is not refused.
    assert_eq!(base_version(&open, cx), file().0);
    press(cx, "mod-enter");
    assert!(!open.page.read_with(cx, |page, _| page.conflict));
    assert_eq!(send_backs_of(&file().1), Some(3));
}

// C1: the poll read the file for the life of the window, also after Settings was closed.
#[gpui::test]
fn the_poll_reads_only_while_settings_is_open_on_the_project(cx: &mut TestAppContext) {
    use crate::app::settings_rules::{SettingsFocus, SettingsPage};

    let (open, cx) = open_settings(cx);
    let first = base_version(&open, cx);
    let dashboard = open.page.read_with(cx, |page, _| page.dashboard.clone());
    dashboard.update(cx, |dashboard, cx| dashboard.close_settings(cx));
    other_client_sets(4);
    poll_once(cx);
    assert_eq!(
        base_version(&open, cx),
        first,
        "the closed page read the file"
    );

    // Opening the page reads once at once, with no tick.
    dashboard.update(cx, |dashboard, cx| {
        let page = SettingsPage::Project(PROJECT.to_owned());
        dashboard.open_settings(Some(page), SettingsFocus::Page, cx)
    });
    cx.run_until_parked();
    assert_eq!(base_version(&open, cx), file().0);
    assert_ne!(base_version(&open, cx), first);
}

/// T-0519 X7: a changed script sends no event, so the page showed the old trust until a restart.
#[gpui::test]
fn the_poll_shows_that_a_changed_script_needs_a_new_approval(cx: &mut TestAppContext) {
    let (open, cx) = open_settings(cx);
    let trust = open.page.read_with(cx, |page, _| page.trust.clone());
    assert!(!trust.read_with(cx, |trust, _| trust.untrusted()));
    fake_daemon::shared().distrust_repo(PROJECT);
    poll_once(cx);
    assert!(trust.read_with(cx, |trust, _| trust.untrusted()));
}
