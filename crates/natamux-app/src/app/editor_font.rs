//! The editor's font size and line height (T-0445, Settings > Editor > Font): the `editorFontSize`
//! and `editorLineHeight` fields of `view.json`. The code views and the diff follow them; a
//! terminal keeps its own font.

use serde_json::{Map, Value};
use theme::{BASE_BUFFER_FONT_SIZE, BufferLineHeight};

use crate::terminals::terminal_font::{MAX_SIZE, MIN_SIZE};

/// The space between the lines of code.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineHeight {
    /// 1.618 times the font size.
    #[default]
    Comfortable,
    /// 1.3 times the font size.
    Standard,
}

impl LineHeight {
    pub const ALL: [LineHeight; 2] = [LineHeight::Comfortable, LineHeight::Standard];

    /// The name in `view.json`.
    pub fn name(self) -> &'static str {
        match self {
            LineHeight::Comfortable => "comfortable",
            LineHeight::Standard => "standard",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            LineHeight::Comfortable => "Comfortable",
            LineHeight::Standard => "Standard",
        }
    }

    pub fn buffer(self) -> BufferLineHeight {
        match self {
            LineHeight::Comfortable => BufferLineHeight::Comfortable,
            LineHeight::Standard => BufferLineHeight::Standard,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EditorFont {
    /// In px at UI zoom 1, from 8 to 32 as the terminal font size.
    pub size: f32,
    pub line_height: LineHeight,
}

impl Default for EditorFont {
    fn default() -> Self {
        EditorFont {
            size: BASE_BUFFER_FONT_SIZE,
            line_height: LineHeight::default(),
        }
    }
}

impl EditorFont {
    /// From the two fields of `view.json`. A size that is no number is the default, one out of
    /// range goes to the nearest limit; an unknown line height is Comfortable.
    pub fn parse(view: &Map<String, Value>) -> Self {
        let default = EditorFont::default();
        EditorFont {
            size: view
                .get("editorFontSize")
                .and_then(Value::as_f64)
                .map(|size| size as f32)
                .filter(|size| size.is_finite())
                .map_or(default.size, |size| size.clamp(MIN_SIZE, MAX_SIZE)),
            line_height: view
                .get("editorLineHeight")
                .and_then(Value::as_str)
                .and_then(|name| LineHeight::ALL.into_iter().find(|each| each.name() == name))
                .unwrap_or_default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn parsed(field: &str, value: Value) -> EditorFont {
        EditorFont::parse(&Map::from_iter([(field.to_owned(), value)]))
    }

    fn size_of(value: Value) -> f32 {
        parsed("editorFontSize", value).size
    }

    #[test]
    fn a_size_out_of_range_is_clamped_and_no_number_is_the_default() {
        assert_eq!(EditorFont::parse(&Map::new()), EditorFont::default());
        assert_eq!(EditorFont::default().size, 13.);
        assert_eq!(size_of(json!(16)), 16.);
        assert_eq!(size_of(json!(14.5)), 14.5);
        assert_eq!(size_of(json!(4)), 8.);
        assert_eq!(size_of(json!(99)), 32.);
        assert_eq!(size_of(json!("x")), 13.);
        assert_eq!(size_of(json!(null)), 13.);
    }

    #[test]
    fn an_unknown_line_height_is_comfortable() {
        let of = |value: Value| parsed("editorLineHeight", value).line_height;
        assert_eq!(of(json!("standard")), LineHeight::Standard);
        assert_eq!(of(json!("comfortable")), LineHeight::Comfortable);
        assert_eq!(of(json!("tight")), LineHeight::Comfortable);
        assert_eq!(of(json!(1.3)), LineHeight::Comfortable);
        assert_eq!(LineHeight::Comfortable.buffer().value(), 1.618);
        assert_eq!(LineHeight::Standard.buffer().value(), 1.3);
    }
}
