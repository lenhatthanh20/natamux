//! The items of the status bar (docs/ui-spec.md 4.28): the toggles and the counts.

use std::rc::Rc;

use gpui::{ClickEvent, Div, px};
use ui::{ButtonLike, Tooltip, prelude::*};

use super::commands::shortcut_of;
use crate::components::chips::tip_with_keys;
use crate::components::icons::icon_path;

pub(super) type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A count as Zed's diagnostics: 24 high, an icon and the number; the words are in `tip`.
pub(super) fn count_item(
    id: &'static str,
    icon_name: &str,
    color: Color,
    count: Label,
    tip: String,
) -> ButtonLike {
    ButtonLike::new(id)
        .height(rems_from_px(24.0_f32).into())
        .tooltip(Tooltip::text(tip))
        .child(
            h_flex()
                .gap(rems_from_px(4.0_f32))
                .child(
                    Icon::from_path(icon_path(icon_name))
                        .size(IconSize::Small)
                        .color(color),
                )
                .child(count),
        )
}

/// The bar of the code index job (T-0434): a `width` x `height` px track in the line colour, filled
/// to `percent` in the accent colour. The same look as the plan limits bar.
pub(super) fn index_bar(percent: u32, width: f32, height: f32, cx: &App) -> Div {
    let colors = cx.theme().colors();
    let share = percent.min(100) as f32 / 100.0;
    div()
        .flex_none()
        .w(px(width))
        .h(px(height))
        .rounded_full()
        .bg(colors.border_variant)
        .child(
            div()
                .h_full()
                .w(px(width * share))
                .rounded_full()
                .bg(colors.text_accent),
        )
}

pub(super) fn item_label(text: impl Into<SharedString>, color: Color) -> Label {
    Label::new(text).size(LabelSize::Small).color(color)
}

fn icon(name: &str) -> Icon {
    Icon::from_path(icon_path(name))
        .size(IconSize::Small)
        .color(Color::Muted)
}

/// A 24 px icon toggle with the tooltip and keys of `command`: the selected look while `on`.
/// Disabled, it shows `why` as its tooltip. A click calls `on_click` itself: an action would
/// start at the focused element, and a hidden or no focused element never reaches Root.
pub(super) fn toggle_item(
    id: &'static str,
    icon_name: &str,
    tip: &'static str,
    command: &'static str,
    on: bool,
    disabled_why: Option<&'static str>,
    on_click: OnClick,
) -> ButtonLike {
    let keys = shortcut_of(command);
    let button = ButtonLike::new(id)
        .height(rems_from_px(24.0_f32).into())
        .toggle_state(on)
        .on_click(move |event, window, cx| on_click(event, window, cx))
        .child(icon(icon_name));
    match disabled_why {
        Some(why) => button.disabled(true).tooltip(Tooltip::text(why)),
        None => button.tooltip(move |window, cx| match keys {
            Some(keys) => tip_with_keys(tip, keys)(window, cx),
            None => Tooltip::text(tip)(window, cx),
        }),
    }
}
