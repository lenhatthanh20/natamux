//! The command field of Settings > General shows what is saved and saves what is typed.

#![allow(clippy::unwrap_used)]

use gpui::{AppContext as _, TestAppContext};

use crate::app::settings_rules::{SettingsFocus, SettingsPage};
use crate::app::settings_view::SettingsView;
use crate::app::test_views;

#[gpui::test]
fn the_typed_command_is_saved_and_shows_again(cx: &mut TestAppContext) {
    let (settings, dashboard, cx) = test_views::init_app(cx, |dashboard, window, cx| {
        cx.new(|cx| SettingsView::new(dashboard, window, cx))
    });
    dashboard.update(cx, |dashboard, cx| {
        dashboard.open_settings(Some(SettingsPage::General), SettingsFocus::Page, cx);
    });
    settings.update_in(cx, |settings, window, cx| {
        settings
            .notify_command
            .field
            .set_text(" ~/bin/me.sh ", window, cx);
        settings.notify_command.apply(cx);
    });
    let saved = dashboard.read_with(cx, |dashboard, _| dashboard.view().notify_command.clone());
    assert_eq!(saved, "~/bin/me.sh");

    settings.update_in(cx, |settings, window, cx| {
        settings.notify_command.field.set_text("", window, cx);
        settings.show(SettingsFocus::Page, window, cx);
    });
    let shown = settings.read_with(cx, |settings, cx| settings.notify_command.field.text(cx));
    assert_eq!(shown, "~/bin/me.sh");
}

#[gpui::test]
fn strict_mode_turns_the_command_off_and_says_why(cx: &mut TestAppContext) {
    let (settings, dashboard, cx) = test_views::init_app(cx, |dashboard, window, cx| {
        cx.new(|cx| SettingsView::new(dashboard, window, cx))
    });
    settings.update_in(cx, |settings, window, cx| {
        settings.notify_command.field.set_text("true", window, cx);
        assert!(settings.notify_command.typed(cx).is_some());
        assert_eq!(settings.notify_command.error(cx), None);
    });
    dashboard.update(cx, |dashboard, _| dashboard.data.security.strict = true);
    settings.read_with(cx, |settings, cx| {
        assert_eq!(settings.notify_command.typed(cx), None);
        assert!(settings.notify_command.error(cx).is_some());
    });
    dashboard.update(cx, |dashboard, _| {
        dashboard.data.security.strict = false;
        dashboard.data.security_read = false;
    });
    settings.read_with(cx, |settings, cx| {
        assert_eq!(settings.notify_command.typed(cx), None);
        assert!(settings.notify_command.error(cx).is_some());
    });
}
