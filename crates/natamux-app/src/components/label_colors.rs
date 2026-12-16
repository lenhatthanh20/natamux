//! Colours of task labels (T-0466, docs/ui-spec.md "Label chip"). The same normalised name gets
//! the same colour everywhere: the user's choice, else a named default, else a hash of the name.
//!
//! This is the one hard-coded colour table of the app. Themes have no label colours, and a label
//! must keep its colour when the user switches theme, so the 13 sets live here, each with a light
//! and a dark value (`label-palette.html` of the spec). Their order is append-only: a saved index
//! must keep its colour.

use std::collections::BTreeMap;

use gpui::{App, Global, Hsla, Rgba};
use theme::ActiveTheme;

pub const PALETTE_LEN: usize = 13;

/// The names of the sets, for the swatch tooltips of the picker.
pub const PALETTE_NAMES: [&str; PALETTE_LEN] = [
    "gold", "silver", "red", "orange", "lime", "green", "teal", "cyan", "blue", "indigo", "purple",
    "pink", "brown",
];

/// `0xRRGGBB` of one set in one look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct HexSet {
    pub bg: u32,
    pub fg: u32,
    pub border: u32,
    pub dot: u32,
}

const fn set(bg: u32, fg: u32, border: u32, dot: u32) -> HexSet {
    HexSet {
        bg,
        fg,
        border,
        dot,
    }
}

/// Light sets, in `PALETTE_NAMES` order.
pub(crate) const LIGHT: [HexSet; PALETTE_LEN] = [
    set(0xe8dfc8, 0x73560d, 0xe3c987, 0xdaa00b),
    set(0xdedfe2, 0x3a3f4a, 0xd8d9de, 0x9aa0ab),
    set(0xe5cccc, 0x821b17, 0xd99391, 0xc32822),
    set(0xe7d4c9, 0x8a3c0f, 0xe1a989, 0xd45911),
    set(0xdae3ce, 0x436218, 0xbad496, 0x7eb82e),
    set(0xcee2d5, 0x1e6736, 0x99d1ac, 0x34b25e),
    set(0xcce4e3, 0x15655e, 0x93d6d1, 0x28bdb1),
    set(0xcae0e6, 0x116278, 0x8ecbdc, 0x1da4c9),
    set(0xcad4e6, 0x133d86, 0x8eabdc, 0x1d5cc9),
    set(0xcccce4, 0x1b1b7e, 0x9393d7, 0x2828bd),
    set(0xd9cee3, 0x542277, 0xba99d2, 0x7d34b2),
    set(0xe4ccdb, 0x7e1b55, 0xd693bb, 0xbd287f),
    set(0xdfd7d1, 0x6b4a2e, 0xcab4a1, 0xa17045),
];

/// Dark sets, in `PALETTE_NAMES` order.
pub(crate) const DARK: [HexSet; PALETTE_LEN] = [
    set(0x565243, 0xf4da9a, 0x927e4a, 0xf6c955),
    set(0x565c65, 0xf2f4f8, 0x8a8e96, 0xf5f7fa),
    set(0x523f46, 0xf0aba8, 0x895052, 0xe46b67),
    set(0x554744, 0xf4bb9a, 0x90634c, 0xf2925a),
    set(0x485548, 0xcde9a5, 0x6e8857, 0xafdb70),
    set(0x3c554f, 0xa8e6bd, 0x52866a, 0x75d795),
    set(0x3a565c, 0xa2ebe5, 0x4d8a8a, 0x6ce0d6),
    set(0x395260, 0x9ddff1, 0x488094, 0x63cce9),
    set(0x394760, 0xa1bff2, 0x486494, 0x6394e9),
    set(0x3a3f5e, 0xb3b3ef, 0x4d508f, 0x6c6ce0),
    set(0x48415d, 0xd1b0e8, 0x6e548a, 0xae75d7),
    set(0x523f55, 0xedabd2, 0x875076, 0xe06caf),
    set(0x4d4a4c, 0xddc5b0, 0x7c6c60, 0xc9a382),
];

/// The colours of one chip. `border` rings the selected chip and swatch of the picker.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LabelColors {
    pub bg: Hsla,
    pub fg: Hsla,
    pub dot: Hsla,
    pub border: Hsla,
}

/// The form a label is compared, coloured and counted by: trimmed, lower case, one space inside.
pub fn label_key(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    words.join(" ").to_lowercase()
}

/// Fan-out labels (`tries-2`) are made by the app, so they stay grey.
pub fn is_neutral_label(name: &str) -> bool {
    label_key(name).starts_with("tries-")
}

/// FNV-1a 32-bit: stable across runs and machines, unlike the std hasher.
fn fnv1a(text: &str) -> u32 {
    let mut hash = 0x811c_9dc5_u32;
    for byte in text.bytes() {
        hash = (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193);
    }
    hash
}

/// The palette index of a normalised `key`: the user's choice, else `implement` gold and
/// `review` silver, else the hash.
pub fn palette_index(key: &str, overrides: &BTreeMap<String, usize>) -> usize {
    if let Some(index) = overrides.get(key).copied().filter(|i| *i < PALETTE_LEN) {
        return index;
    }
    match key {
        "implement" => 0,
        "review" => 1,
        _ => fnv1a(key) as usize % PALETTE_LEN,
    }
}

fn hsla(hex: u32) -> Hsla {
    let channel = |shift: u32| ((hex >> shift) & 0xff) as f32 / 255.;
    Hsla::from(Rgba {
        r: channel(16),
        g: channel(8),
        b: channel(0),
        a: 1.,
    })
}

/// One set of the palette; an index past the end wraps.
pub fn palette_colors(index: usize, dark: bool) -> LabelColors {
    let table = if dark { &DARK } else { &LIGHT };
    let set = table[index % PALETTE_LEN];
    LabelColors {
        bg: hsla(set.bg),
        fg: hsla(set.fg),
        dot: hsla(set.dot),
        border: hsla(set.border),
    }
}

/// The user's label colours of `view.json`, kept where every view can read them.
struct LabelOverrides(BTreeMap<String, usize>);

impl Global for LabelOverrides {}

/// Keeps the user's choices for `label_colors`. Call it with `ViewState::label_colors` after each
/// change of them.
pub fn set_overrides(map: &BTreeMap<String, usize>, cx: &mut App) {
    let known = cx.try_global::<LabelOverrides>();
    if known.is_some_and(|now| now.0 == *map) {
        return;
    }
    cx.set_global(LabelOverrides(map.clone()));
}

/// The palette index `name` shows with now, for the picker.
pub fn label_index(name: &str, cx: &App) -> usize {
    let key = label_key(name);
    match cx.try_global::<LabelOverrides>() {
        Some(overrides) => palette_index(&key, &overrides.0),
        None => palette_index(&key, &BTreeMap::new()),
    }
}

/// The colours of a label chip in the current look.
pub fn label_colors(name: &str, cx: &App) -> LabelColors {
    let theme = cx.theme();
    if is_neutral_label(name) {
        let colors = theme.colors();
        return LabelColors {
            bg: colors.element_background,
            fg: colors.text_muted,
            dot: colors.text_muted,
            border: colors.border,
        };
    }
    palette_colors(label_index(name, cx), !theme.appearance.is_light())
}

#[cfg(test)]
#[path = "label_colors_tests.rs"]
mod tests;
