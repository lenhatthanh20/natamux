//! The `tasks-label-filter` shot (T-0466): All tasks filtered by two labels, with the label
//! filter's menu open, so the narrow table's tags after the title, the header chip and
//! the menu all show.

use gpui::{App, Entity, Window, point, px};

use super::dashboard::Dashboard;
use crate::tasks::label_filter::{LabelMenu, open_menu};
use crate::tasks::label_filter_rules::LabelFilter;

/// Labels of the fake's tasks: `ui` is on several, `bug` on two.
const PICKED: [&str; 2] = ["bug", "ui"];
/// About under the header's Label button; its place moves with the width.
const MENU_AT: (f32, f32) = (360.0, 76.0);

pub fn enter(dashboard: &Entity<Dashboard>, window: &mut Window, cx: &mut App) {
    let mut filter = LabelFilter::default();
    for name in PICKED {
        filter.toggle(name);
    }
    dashboard.update(cx, |dashboard, cx| dashboard.set_label_filter(filter, cx));
    let menu = LabelMenu::of(dashboard.read(cx));
    let at = point(px(MENU_AT.0), px(MENU_AT.1));
    open_menu(dashboard, menu, at, window, cx);
}
