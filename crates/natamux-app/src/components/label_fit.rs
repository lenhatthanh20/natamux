//! One line of task label tags (T-0466): the tags in stored order while they fit, the rest as
//! `+N`. Tags are measured with the text system, as `sidebar/blur_bar.rs` measures text, so the
//! line never wraps or cuts a tag.

use gpui::AnyElement;
use ui::prelude::*;

use super::chips::{
    MORE_PAD, TAG_BORDER, TAG_HEIGHT, TAG_ICON, TAG_ICON_GAP, TAG_MAX_WIDTH, TAG_PAD, TAG_PAD_LEFT,
    TAG_TEXT, label_tag, more_tag,
};
use super::label_colors::label_key;
use crate::tasks::edit_rules::label_text;

/// Space between two tags of a line, in px at the base rem.
pub const LINE_GAP: f32 = 5.0;
/// The base size of the rem: sizes are in px at this rem, then follow the UI size.
const BASE_REM: f32 = 16.0;
/// The outline of `+N` (`border_1`), which does not follow the UI size.
const MORE_BORDER: f32 = 2.0;

/// How many tags of `widths` show, and how many go into `+N`. All that fit show; else the most
/// that fit next to `+N`; if not even one does, only `+N`.
pub fn chips_that_fit(
    widths: &[f32],
    more_width: impl Fn(usize) -> f32,
    available: f32,
    gap: f32,
) -> (usize, usize) {
    let count = widths.len();
    let row = |shown: usize| -> f32 {
        let tags: f32 = widths.iter().take(shown).sum();
        tags + gap * shown.saturating_sub(1) as f32
    };
    if row(count) <= available {
        return (count, 0);
    }
    for shown in (1..count).rev() {
        let hidden = count - shown;
        if row(shown) + gap + more_width(hidden) <= available {
            return (shown, hidden);
        }
    }
    (0, count)
}

/// The width of a tag whose name is `text_width` wide, both at `scale` times the base rem.
pub fn tag_width(text_width: f32, scale: f32, blurred: bool) -> f32 {
    if blurred {
        return TAG_HEIGHT * scale;
    }
    let frame = (TAG_PAD_LEFT + TAG_ICON + TAG_ICON_GAP + TAG_PAD) * scale + TAG_BORDER;
    (frame + text_width).min(TAG_MAX_WIDTH * scale)
}

/// The width of `+N` whose text is `text_width` wide.
pub fn more_width_of(text_width: f32, scale: f32) -> f32 {
    MORE_PAD * 2.0 * scale + text_width + MORE_BORDER
}

/// The UI size against the base rem: 1 at the default size.
pub fn scale_of(window: &Window) -> f32 {
    f32::from(window.rem_size()) / BASE_REM
}

/// The width of `text` in the tag font at `scale`.
fn text_width(text: &str, scale: f32, window: &Window, cx: &App) -> f32 {
    let size = TAG_TEXT * scale;
    let system = cx.text_system();
    let font_id = system.resolve_font(&window.text_style().font());
    text.chars()
        .map(|ch| {
            system
                .advance(font_id, px(size), ch)
                .map_or(size * 0.6, |advance| f32::from(advance.width))
        })
        .sum()
}

/// The width a tag of `name` takes in this window.
pub fn label_chip_width(name: &str, blurred: bool, window: &Window, cx: &App) -> f32 {
    let scale = scale_of(window);
    let text = if blurred {
        0.0
    } else {
        text_width(&label_text(&label_key(name)), scale, window, cx)
    };
    tag_width(text, scale, blurred)
}

/// One line of tags for `labels` in `available` px, with `+N` for the rest. Its tooltip lists the
/// hidden names, except when blurred: blur hides every label name.
pub fn label_row(
    labels: &[String],
    available: f32,
    blurred: bool,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let scale = scale_of(window);
    let widths: Vec<f32> = labels
        .iter()
        .map(|name| label_chip_width(name, blurred, window, cx))
        .collect();
    let more = |hidden: usize| {
        let text = text_width(&format!("+{hidden}"), scale, window, cx);
        more_width_of(text, scale)
    };
    let (shown, hidden) = chips_that_fit(&widths, more, available, LINE_GAP * scale);
    h_flex()
        .min_w_0()
        .overflow_hidden()
        .gap(rems_from_px(LINE_GAP))
        .children(
            labels
                .iter()
                .take(shown)
                .map(|name| label_tag(name, blurred, cx)),
        )
        .when(hidden > 0, |row| {
            // Blur hides every name, the tooltip's too.
            let names = labels.iter().skip(shown).filter(|_| !blurred);
            let names = names.map(|name| label_key(name)).collect();
            row.child(more_tag(hidden, names, cx))
        })
        .into_any_element()
}

#[cfg(test)]
#[path = "label_fit_tests.rs"]
mod tests;
