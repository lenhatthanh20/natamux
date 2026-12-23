//! Parts of `view.json` with rules of their own: the layout of main, the switches of the diff,
//! the folded sections of the details panel, the user's label colours.
//! `app/view_state.rs` reads and writes the whole file.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::app::appearance_rules::clamp_zoom_level;
use crate::components::label_colors::PALETTE_LEN;
use crate::files::file_types::{Associations, clean, lang_named};

/// Folded sections of the details panel kept at most (`natamux.section.<id>`).
pub(crate) const MAX_SECTIONS: usize = 50;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    #[default]
    Table,
    Board,
    Progress,
}

impl Layout {
    pub(crate) fn parse(value: Option<&Value>) -> Self {
        match value.and_then(Value::as_str) {
            Some("board") => Layout::Board,
            Some("progress") => Layout::Progress,
            _ => Layout::Table,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Layout::Table => "table",
            Layout::Board => "board",
            Layout::Progress => "progress",
        }
    }
}

/// The switches of the diff, with the defaults of the web.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiffFlags {
    pub side_by_side: bool,
    pub collapse_unchanged: bool,
    pub ignore_whitespace: bool,
    pub show_moves: bool,
    pub wrap_prose: bool,
    pub wrap_code: bool,
    /// Zed's `show_whitespaces: "all"` in every editor (T-0316).
    pub show_whitespace: bool,
}

impl Default for DiffFlags {
    fn default() -> Self {
        DiffFlags {
            side_by_side: true,
            collapse_unchanged: true,
            ignore_whitespace: true,
            show_moves: false,
            wrap_prose: true,
            wrap_code: false,
            show_whitespace: false,
        }
    }
}

impl DiffFlags {
    pub(crate) fn parse(value: Option<&Value>) -> Self {
        let default = DiffFlags::default();
        let get = |name: &str, fallback: bool| flag(value.and_then(|map| map.get(name)), fallback);
        DiffFlags {
            side_by_side: get("sideBySide", default.side_by_side),
            collapse_unchanged: get("collapseUnchanged", default.collapse_unchanged),
            ignore_whitespace: get("ignoreWhitespace", default.ignore_whitespace),
            show_moves: get("showMoves", default.show_moves),
            wrap_prose: get("wrapProse", default.wrap_prose),
            wrap_code: get("wrapCode", default.wrap_code),
            show_whitespace: get("showWhitespace", default.show_whitespace),
        }
    }

    pub(crate) fn to_json(self) -> Value {
        json!({
            "sideBySide": self.side_by_side,
            "collapseUnchanged": self.collapse_unchanged,
            "ignoreWhitespace": self.ignore_whitespace,
            "showMoves": self.show_moves,
            "wrapProse": self.wrap_prose,
            "wrapCode": self.wrap_code,
            "showWhitespace": self.show_whitespace,
        })
    }
}

pub(crate) fn flag(value: Option<&Value>, fallback: bool) -> bool {
    value.and_then(Value::as_bool).unwrap_or(fallback)
}

pub(crate) fn text_or(value: Option<&Value>, fallback: &str) -> String {
    value.and_then(Value::as_str).unwrap_or(fallback).to_owned()
}

pub(crate) fn text_of(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(str::to_owned)
}

pub(crate) fn panel_width_of(value: Option<&Value>, default: f32, min: f32, max: f32) -> f32 {
    value
        .and_then(Value::as_f64)
        .map_or(default, |width| (width as f32).clamp(min, max))
}

/// The newest choice last; the oldest go when there are too many.
pub(crate) fn with_section(
    current: &[(String, bool)],
    id: &str,
    open: bool,
) -> Vec<(String, bool)> {
    let mut next: Vec<(String, bool)> = current
        .iter()
        .filter(|(each, _)| each != id)
        .cloned()
        .collect();
    next.push((id.to_owned(), open));
    let extra = next.len().saturating_sub(MAX_SECTIONS);
    next.drain(..extra);
    next
}

/// Not a number: 0. A number out of range: the nearest level.
pub(crate) fn zoom_level_of(value: Option<&Value>) -> i32 {
    // `as` saturates, so a huge number still lands on a limit.
    clamp_zoom_level(value.and_then(Value::as_f64).unwrap_or(0.).round() as i32)
}

/// `labelColors`; an index the palette does not have is dropped, so the label gets its default.
pub(crate) fn label_colors_of(value: Option<&Value>) -> BTreeMap<String, usize> {
    let Some(map) = value.and_then(Value::as_object) else {
        return BTreeMap::new();
    };
    map.iter()
        .filter_map(|(key, index)| Some((key.clone(), usize::try_from(index.as_u64()?).ok()?)))
        .filter(|(key, index)| !key.is_empty() && *index < PALETTE_LEN)
        .collect()
}

pub(crate) fn label_colors_json(colors: &BTreeMap<String, usize>) -> Value {
    let map: Map<String, Value> = colors
        .iter()
        .map(|(key, index)| (key.clone(), Value::from(*index)))
        .collect();
    Value::Object(map)
}

/// The extra extensions of `fileAssociations`; an entry whose language the app does not have is
/// dropped.
pub(crate) fn associations_of(value: Option<&Value>) -> Associations {
    let Some(map) = value.and_then(Value::as_object) else {
        return Vec::new();
    };
    map.iter()
        .filter_map(|(from, to)| Some((clean(from), lang_named(to.as_str()?)?.name.to_owned())))
        .filter(|(from, _)| !from.is_empty())
        .collect()
}
