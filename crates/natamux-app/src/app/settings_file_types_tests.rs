//! The Extensions field shows what is saved each time Settings opens, though the view was made
//! with the window (the `settings-editor` shot showed an empty field).

#![allow(clippy::unwrap_used)]

use gpui::{AppContext as _, TestAppContext};

use crate::app::settings_rules::{SettingsFocus, SettingsPage};
use crate::app::settings_view::SettingsView;
use crate::app::test_views;
use crate::app::view_state::ViewState;

#[gpui::test]
fn opening_settings_shows_the_saved_extensions(cx: &mut TestAppContext) {
    let (settings, dashboard, cx) = test_views::init_app(cx, |dashboard, window, cx| {
        cx.new(|cx| SettingsView::new(dashboard, window, cx))
    });
    let field = |cx: &mut gpui::VisualTestContext| {
        settings.read_with(cx, |settings, cx| settings.file_types.field.text(cx))
    };
    assert_eq!(field(cx), "");
    dashboard.update(cx, |dashboard, cx| {
        let view = ViewState {
            file_associations: vec![("phpx".into(), "PHP".into())],
            ..ViewState::default()
        };
        dashboard.use_view(view, cx);
        dashboard.open_settings(Some(SettingsPage::Editor), SettingsFocus::Page, cx);
    });
    settings.update_in(cx, |settings, window, cx| {
        settings.show(SettingsFocus::Page, window, cx)
    });
    cx.run_until_parked();
    assert_eq!(field(cx), "phpx");
}
