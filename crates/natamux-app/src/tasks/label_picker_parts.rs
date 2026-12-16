//! What the label picker draws (T-0466, spec layout table): a chip with ×, a type-ahead row, and
//! the colour row of the popover.

use std::rc::Rc;

use gpui::{AnyElement, MouseButton, MouseDownEvent};
use ui::{Tooltip, prelude::*};

use super::label_picker_rules::{Suggestion, VISIBLE_ROWS};
use crate::components::label_colors::{
    PALETTE_LEN, PALETTE_NAMES, label_colors, label_index, label_key, palette_colors,
};

/// The height of a type-ahead row, in px.
const ROW_HEIGHT: f32 = 26.0;
/// The type-ahead list: `VISIBLE_ROWS` rows and its padding, then it scrolls.
pub(super) const LIST_MAX_HEIGHT: f32 = ROW_HEIGHT * VISIBLE_ROWS as f32 + 8.0;
/// Sizes in px: a picker chip is taller than a list tag and has room for ×.
const CHIP_HEIGHT: f32 = 20.0;
const CHIP_TEXT: f32 = 12.0;
const CHIP_MAX_WIDTH: f32 = 200.0;
const ROW_DOT: f32 = 8.0;
const SWATCH: f32 = 18.0;
const GAP: f32 = 5.0;
const CAPTION: f32 = 11.0;

fn dot(size: f32, color: gpui::Hsla) -> Div {
    div()
        .flex_none()
        .size(rems_from_px(size))
        .rounded_full()
        .bg(color)
}

/// A label of the picker: its name on its colour, and × to remove it; no dot, as every tag.
/// `ringed` marks the chip the colour row sets; a click on the chip picks it.
pub fn picker_chip(
    name: &str,
    ringed: bool,
    on_pick: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    on_remove: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let colors = label_colors(name, cx);
    let key = label_key(name);
    let (chip_key, remove_key) = (key.clone(), key.clone());
    let cross = Icon::new(IconName::Close)
        .size(IconSize::XSmall)
        .color(Color::Custom(colors.fg));
    let remove = div()
        .flex_none()
        .cursor_pointer()
        .debug_selector(move || format!("LABEL_REMOVE-{remove_key}"))
        // The chip under it must not take the click as a pick.
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            cx.stop_propagation();
            on_remove(event, window, cx);
        })
        .child(cross);
    let border = if ringed { colors.border } else { colors.bg };
    h_flex()
        .flex_none()
        .h(rems_from_px(CHIP_HEIGHT))
        .max_w(rems_from_px(CHIP_MAX_WIDTH))
        .pl(rems_from_px(7.0_f32))
        .pr(rems_from_px(4.0_f32))
        .gap(rems_from_px(GAP))
        .rounded(rems_from_px(CHIP_HEIGHT / 2.0))
        .border_1()
        .border_color(border)
        .bg(colors.bg)
        .cursor_pointer()
        .debug_selector(move || format!("LABEL_CHIP-{chip_key}"))
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            cx.stop_propagation();
            on_pick(event, window, cx);
        })
        .child(
            Label::new(SharedString::from(key))
                .size(LabelSize::Custom(rems_from_px(CHIP_TEXT)))
                .color(Color::Custom(colors.fg))
                .truncate(),
        )
        .child(remove)
        .into_any_element()
}

/// A type-ahead row: the label's dot, its name and its task count, or the Create row of a new
/// name with the colour it will get.
pub fn suggestion_row(
    row: &Suggestion,
    highlighted: bool,
    on_add: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let hover = cx.theme().colors().ghost_element_hover;
    let name = row.name().to_string();
    let (text, note) = match row {
        Suggestion::Create(name) => {
            let palette = PALETTE_NAMES.get(label_index(name, cx)).copied();
            let note = format!("new, {}", palette.unwrap_or_default());
            (format!("Create \"{name}\""), note)
        }
        Suggestion::Known { name, count } => (name.clone(), count.to_string()),
    };
    let selector = name.clone();
    let title = Label::new(text)
        .size(LabelSize::Custom(rems_from_px(13.0_f32)))
        .truncate();
    h_flex()
        .id(SharedString::from(format!("label-row-{name}")))
        .w_full()
        .flex_none()
        .h(rems_from_px(ROW_HEIGHT))
        .px(rems_from_px(8.0_f32))
        .gap(rems_from_px(8.0_f32))
        .rounded(rems_from_px(5.0_f32))
        .cursor_pointer()
        .when(highlighted, |this| this.bg(hover))
        .hover(move |style| style.bg(hover))
        .debug_selector(move || format!("LABEL_ROW-{selector}"))
        // Mouse down, not click: the text box keeps the focus, so the list stays open.
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            cx.stop_propagation();
            on_add(event, window, cx);
        })
        .child(dot(ROW_DOT, label_colors(&name, cx).dot))
        .child(div().flex_1().min_w_0().child(title))
        .child(caption(note))
        .into_any_element()
}

fn caption(text: String) -> Label {
    Label::new(text)
        .size(LabelSize::Custom(rems_from_px(CAPTION)))
        .color(Color::Muted)
}

/// The colour of `name` on every task: a caption, the 13 swatches (they wrap to fit), then the
/// colour's name and Reset. The ring marks the colour it has now.
pub fn colour_row(
    name: &str,
    overridden: bool,
    on_swatch: impl Fn(&usize, &mut Window, &mut App) + 'static,
    on_reset: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let dark = !theme.appearance.is_light();
    let colors = theme.colors();
    let current = label_index(name, cx);
    let on_swatch = Rc::new(on_swatch);
    let mut swatches = Vec::new();
    for index in 0..PALETTE_LEN {
        let fill = palette_colors(index, dark).dot;
        let ring = if index == current { colors.text } else { fill };
        let on_swatch = on_swatch.clone();
        let tip = PALETTE_NAMES.get(index).copied().unwrap_or_default();
        swatches.push(
            div()
                .id(("label-swatch", index))
                .flex_none()
                .size(rems_from_px(SWATCH))
                .rounded_full()
                .border_2()
                .border_color(ring)
                .bg(fill)
                .cursor_pointer()
                .debug_selector(move || format!("LABEL_SWATCH-{index}"))
                .tooltip(Tooltip::text(tip))
                .on_click(move |_, window, cx| on_swatch(&index, window, cx)),
        );
    }
    let palette = PALETTE_NAMES.get(current).copied().unwrap_or_default();
    let how = if overridden { "override" } else { "automatic" };
    let reset = div()
        .cursor_pointer()
        .debug_selector(|| "LABEL_COLOUR_RESET".to_string())
        .on_mouse_down(MouseButton::Left, on_reset)
        .child(caption("Reset".to_string()).color(Color::Accent));
    v_flex()
        .w_full()
        .child(
            div()
                .px(rems_from_px(8.0_f32))
                .pt(rems_from_px(4.0_f32))
                .pb(rems_from_px(2.0_f32))
                .child(caption(format!("Colour of \"{name}\" (all tasks)"))),
        )
        .child(
            h_flex()
                .flex_wrap()
                .gap(rems_from_px(GAP))
                .px(rems_from_px(8.0_f32))
                .pt(rems_from_px(4.0_f32))
                .pb(rems_from_px(6.0_f32))
                .children(swatches),
        )
        .child(
            h_flex()
                .gap(rems_from_px(4.0_f32))
                .px(rems_from_px(8.0_f32))
                .pb(rems_from_px(4.0_f32))
                .child(caption(format!("{palette} ({how}) \u{b7}")))
                .child(reset),
        )
        .into_any_element()
}
