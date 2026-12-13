//! The look of a `ContextMenu` (T-0430, mockup A "Slack"): sizes, the colours of a lit row,
//! and the rows that only show text or a line. Values in px at UI size 16; they scale as rems.

use gpui::{
    AnyElement, App, FontWeight, Hsla, IntoElement, ParentElement, Rems, SharedString, Styled, div,
};
use theme::ActiveTheme;

use crate::color::Color;
use crate::icon::IconPosition;
use crate::label::{Label, LabelCommon, LabelSize};
use crate::spacing::{h_flex, rems_from_px};

pub(super) fn row_height() -> Rems {
    rems_from_px(30_f32)
}

/// `ListItem` already pads its content by 6 px; this makes the row's side padding 16.
pub(super) fn extra_side() -> Rems {
    rems_from_px(10_f32)
}

pub(super) fn side() -> Rems {
    rems_from_px(16_f32)
}

pub(super) fn icon_gap() -> Rems {
    rems_from_px(10_f32)
}

/// Text of every menu row, kit and app rows alike: 13 px, as `docs/ui-spec.md` 4.13 says.
pub(super) fn label_size() -> LabelSize {
    LabelSize::Custom(rems_from_px(13_f32))
}

pub(super) fn key_size() -> Rems {
    rems_from_px(12_f32)
}

impl super::ContextMenu {
    /// The label size of a menu row, for rows the app draws with `custom_entry` / `custom_row`.
    pub fn label_size() -> LabelSize {
        label_size()
    }
}

pub(super) fn key_gap() -> Rems {
    rems_from_px(16_f32)
}

/// Room above the first row and below the last; the owner asked for more than 6 (T-0430).
pub(super) fn frame_pad_y() -> Rems {
    rems_from_px(10_f32)
}

pub(super) fn frame_radius() -> Rems {
    rems_from_px(10_f32)
}

pub(super) fn min_width() -> Rems {
    rems_from_px(240_f32)
}

/// A text row of a menu with icons starts under the labels: side + icon 16 + gap 10.
fn text_indent(icons: bool) -> Rems {
    rems_from_px(if icons { 42_f32 } else { 16_f32 })
}

/// The colours of an entry's label, icon and keys.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(super) struct Tones {
    pub label: Color,
    pub icon: Color,
    pub keys: Color,
}

/// The tones of an entry. A lit row has the accent fill, so all its parts take `on_accent`;
/// a danger entry (icon in `Error`) also has a red label at rest.
pub(super) fn entry_tones(
    off: bool,
    toggle: bool,
    icon_color: Option<Color>,
    lit: bool,
    on_accent: Color,
) -> Tones {
    if off {
        return Tones {
            label: Color::Disabled,
            icon: Color::Muted,
            keys: Color::Disabled,
        };
    }
    if lit {
        return Tones {
            label: on_accent,
            icon: on_accent,
            keys: on_accent,
        };
    }
    let usual = if toggle {
        Color::Accent
    } else {
        Color::Default
    };
    let icon = icon_color.unwrap_or(usual);
    let label = if icon == Color::Error {
        Color::Error
    } else {
        Color::Default
    };
    Tones {
        label,
        icon,
        keys: Color::Muted,
    }
}

/// Where a toggle's check mark goes. An entry with its own icon keeps the icon first and moves
/// the mark to the end, so every row of a menu starts with an icon.
pub(super) fn mark_side(side: IconPosition, has_icon: bool) -> IconPosition {
    if has_icon { IconPosition::End } else { side }
}

/// The row the pointer is over after it enters (`on`) or leaves row `ix`.
pub(super) fn next_hovered(now: Option<usize>, ix: usize, on: bool) -> Option<usize> {
    match (on, now) {
        (true, _) => Some(ix),
        (false, Some(was)) if was == ix => None,
        (false, was) => was,
    }
}

/// The key's pick after the pointer enters (`on`) or leaves a row: the pointer's row takes over,
/// so only one row is lit and Enter never runs a row the pointer is not on.
pub(super) fn pick_after_hover(picked: Option<usize>, on: bool) -> Option<usize> {
    if on { None } else { picked }
}

/// The fill of a lit row and the colour of what sits on it.
pub(super) fn lit_colors(cx: &App) -> (Hsla, Color) {
    let colors = cx.theme().colors();
    (
        colors.text_accent,
        Color::Custom(colors.elevated_surface_background),
    )
}

/// A 1 px line from edge to edge.
pub(super) fn separator(cx: &App) -> AnyElement {
    div()
        .w_full()
        .h_px()
        .my(rems_from_px(6_f32))
        .bg(cx.theme().colors().border)
        .into_any_element()
}

/// A group title: small, muted, semibold, 24 px high.
pub(super) fn heading(text: SharedString) -> AnyElement {
    h_flex()
        .w_full()
        .h(rems_from_px(24_f32))
        .px(side())
        .child(
            Label::new(text)
                .size(LabelSize::Small)
                .color(Color::Muted)
                .weight(FontWeight::SEMIBOLD)
                .truncate(),
        )
        .into_any_element()
}

/// A line of text that cannot be picked, such as a hint under an entry.
pub(super) fn text_row(text: SharedString, icons: bool) -> AnyElement {
    div()
        .w_full()
        .pl(text_indent(icons))
        .pr(side())
        .py(rems_from_px(2_f32))
        .child(Label::new(text).size(LabelSize::Small).color(Color::Muted))
        .into_any_element()
}
