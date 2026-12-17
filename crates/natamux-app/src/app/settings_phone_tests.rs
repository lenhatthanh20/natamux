//! Regression (T-0472 F11): Pair phone compares with the devices read just before the code, so a
//! phone paired since the page last read (another window, the CLI) gives no "Paired" toast and
//! does not hide the new code. A phone paired after the code does.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};

use super::POLL;
use crate::app::fake_daemon;
use crate::app::settings_rules::{SettingsFocus, SettingsPage};
use crate::app::settings_view::SettingsView;
use crate::app::test_views;
use crate::components::toasts::{Toaster, shown_texts};

fn paired_toasts(cx: &mut VisualTestContext) -> Vec<String> {
    let texts = cx.update(|_, cx| shown_texts(cx));
    texts
        .into_iter()
        .filter(|t| t.starts_with("Paired"))
        .collect()
}

fn code_shown(settings: &Entity<SettingsView>, cx: &mut VisualTestContext) -> bool {
    settings.read_with(cx, |settings, _| settings.phone.code.is_some())
}

fn poll_once(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(POLL);
    cx.run_until_parked();
}

#[gpui::test]
fn a_phone_paired_before_the_code_is_not_taken_for_a_new_one(cx: &mut TestAppContext) {
    let (settings, dashboard, cx) = test_views::init_app(cx, |dashboard, window, cx| {
        cx.new(|cx| SettingsView::new(dashboard, window, cx))
    });
    cx.update(|_, cx| {
        Toaster::init(cx);
    });
    fake_daemon::shared().use_mobile_fixture();
    dashboard.update(cx, |dashboard, cx| {
        dashboard.open_settings(Some(SettingsPage::Phone), SettingsFocus::Page, cx);
    });
    settings.update(cx, |settings, cx| settings.phone.refresh(cx));
    cx.run_until_parked();

    // Paired from another window while the page shows its last read.
    fake_daemon::shared().pair_phone("Old phone");
    settings.update(cx, |settings, cx| settings.show_pairing(cx));
    cx.run_until_parked();
    assert!(code_shown(&settings, cx));
    poll_once(cx);
    assert!(paired_toasts(cx).is_empty(), "{:?}", paired_toasts(cx));
    assert!(code_shown(&settings, cx));

    fake_daemon::shared().pair_phone("New phone");
    poll_once(cx);
    assert_eq!(paired_toasts(cx), ["Paired New phone."]);
    assert!(!code_shown(&settings, cx));
}
