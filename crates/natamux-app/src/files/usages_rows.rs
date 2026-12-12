//! The rows of the usages popup and of Choose Declaration (T-0443), and the plain rules behind
//! them: status text, short path, header name, first selection, type to select and the pieces of
//! a line (the name in bold, the typed text marked). Colours are theme tokens: a selected row is
//! the context menu's lit row.

use std::ops::Range;

use gpui::{FontWeight, HighlightStyle, Hsla, StyledText};
use natamux_proto::workspaces::symbols::{SymbolHit, UsageList};
use ui::prelude::*;

use super::file_icon_view::file_icon;
use super::nav_history::Place;
use crate::components::icons::icon_path;

pub const ROW_HEIGHT: f32 = 24.;
/// The widest the short path column gets, in px, and the width of one char of it.
const PATH_MAX_PX: f32 = 280.;
const CHAR_PX: f32 = 7.;
pub const SEARCHING: &str = "Searching\u{2026}";
pub const MORE_USAGES: &str = "more usages";
pub const OUT_OF_TIME: &str = "The search ran out of time. Some usages are missing.";
pub const MORE_DECLARATIONS: &str = "More declarations are not shown.";

/// One usage: a place and the line it is on, the name inside the line in chars.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsageRow {
    pub place: Place,
    pub line_text: String,
    pub range: (u32, u32),
    /// The place the command came from.
    pub current: bool,
}

/// One declaration of Choose Declaration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeclRow {
    pub place: Place,
    pub name: String,
    pub kind: String,
    pub text: String,
    pub container: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Usage(UsageRow),
    Declaration(DeclRow),
}

impl Item {
    pub fn place(&self) -> &Place {
        match self {
            Item::Usage(row) => &row.place,
            Item::Declaration(row) => &row.place,
        }
    }

    pub fn current(&self) -> bool {
        matches!(self, Item::Usage(row) if row.current)
    }

    /// The texts type to select looks in: for a usage its short path, line number and line text,
    /// for a declaration its text, container and path.
    pub fn fields(&self) -> Vec<String> {
        match self {
            Item::Usage(row) => vec![
                short_path(&row.place.path),
                (row.place.row + 1).to_string(),
                row.line_text.clone(),
            ],
            Item::Declaration(row) => vec![
                row.text.clone(),
                row.container.clone().unwrap_or_default(),
                row.place.path.clone(),
            ],
        }
    }
}

/// One page of an answer: its rows, and what the popup does next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub rows: Vec<UsageRow>,
    /// The path to ask the next page after; None at the end.
    pub next: Option<String>,
    /// The search ran out of time: some usages are missing.
    pub timed_out: bool,
}

/// The rows of the daemon's `list`; `current` is the place the command came from.
pub fn page_of(list: UsageList, current: Option<&Place>) -> Page {
    let rows = list.usages.into_iter().map(|usage| {
        let place = Place {
            path: usage.path,
            row: usage.row,
            column: usage.column,
        };
        UsageRow {
            current: current == Some(&place),
            place,
            line_text: usage.line_text,
            range: usage.range,
        }
    });
    Page {
        rows: rows.collect(),
        next: list.next,
        timed_out: list.truncated.as_deref() == Some("time"),
    }
}

/// A hit of the index as a row of Choose Declaration.
pub fn decl_row(name: &str, hit: SymbolHit) -> DeclRow {
    DeclRow {
        name: name.to_owned(),
        place: Place {
            path: hit.path,
            row: hit.row,
            column: hit.column,
        },
        kind: hit.kind,
        text: hit.text,
        container: hit.container,
    }
}

/// The path of a usage row: the file name for a file at the root, `folder/File.php` one level
/// deep, else `first-folder/…/File.php`.
pub fn short_path(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').collect();
    match parts.as_slice() {
        [first, .., last] if parts.len() > 2 => format!("{first}/\u{2026}/{last}"),
        _ => path.to_owned(),
    }
}

/// `…/` and the last folder of the file, as the header and a declaration row show it. Empty for a
/// file at the root.
pub fn folder_text(path: &str) -> String {
    let mut parts = path.rsplit('/').skip(1);
    match parts.next() {
        Some(folder) => format!("\u{2026}/{folder}"),
        None => String::new(),
    }
}

/// "1 usage", "12 usages", "112+ usages" while more may come.
pub fn status_text(count: usize, incomplete: bool) -> String {
    match (count, incomplete) {
        (1, false) => "1 usage".to_owned(),
        (_, false) => format!("{count} usages"),
        (_, true) => format!("{count}+ usages"),
    }
}

/// The bold word before the name in the header.
pub fn kind_label(kind: &str, parameter: bool) -> &'static str {
    match (kind, parameter) {
        (_, true) => "Parameter",
        ("class", _) => "Class",
        ("function", _) => "Function",
        ("method", _) => "Method",
        ("const", _) => "Constant",
        ("property", _) => "Property",
        ("variable", _) => "Variable",
        _ => "Symbol",
    }
}

/// The name in the header: a class by its full name, a member as `\Ns\Class.name`, anything else
/// as it is.
pub fn header_name(kind: &str, name: &str, class: Option<&str>) -> String {
    let full = |class: &str| {
        if class.contains('\\') && !class.starts_with('\\') {
            format!("\\{class}")
        } else {
            class.to_owned()
        }
    };
    match (kind, class) {
        ("class", Some(class)) => full(class),
        ("method" | "property" | "const", Some(class)) => format!("{}.{name}", full(class)),
        _ => name.to_owned(),
    }
}

/// The first row selected, or the one after it when it is the Current one.
pub fn first_selected(items: &[Item]) -> usize {
    usize::from(items.len() > 1 && items.first().is_some_and(Item::current))
}

fn fold(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

/// The byte ranges of `typed` in `text`, in any case, one after the other.
pub fn marks(text: &str, typed: &str) -> Vec<Range<usize>> {
    let needle: Vec<char> = typed.chars().map(fold).collect();
    let hay: Vec<(usize, char)> = text.char_indices().map(|(at, c)| (at, fold(c))).collect();
    let n = needle.len();
    let mut found = Vec::new();
    let mut at = 0;
    while n > 0 && at + n <= hay.len() {
        let same = hay[at..at + n]
            .iter()
            .map(|(_, c)| *c)
            .eq(needle.iter().copied());
        if same {
            let end = hay.get(at + n).map_or(text.len(), |(byte, _)| *byte);
            found.push(hay[at].0..end);
            at += n;
        } else {
            at += 1;
        }
    }
    found
}

/// Whether any of `fields` holds `typed`, in any case.
pub fn text_matches(fields: &[String], typed: &str) -> bool {
    fields.iter().any(|field| !marks(field, typed).is_empty())
}

/// The row to select after typing: the first matching row from `from` down, then from the top.
/// None keeps the selection.
pub fn select_by_text(count: usize, from: usize, matches: impl Fn(usize) -> bool) -> Option<usize> {
    (from..count)
        .chain(0..from.min(count))
        .find(|row| matches(*row))
}

/// The byte range of the chars `chars` of `text`, cut to the text.
pub fn byte_range(text: &str, chars: (u32, u32)) -> Range<usize> {
    let at = |index: u32| {
        text.char_indices()
            .nth(index as usize)
            .map_or(text.len(), |(byte, _)| byte)
    };
    at(chars.0)..at(chars.1.max(chars.0))
}

/// `text` cut to `max` chars with `…` in the middle.
pub fn middle_cut(text: &str, max: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max || max < 3 {
        return text.to_owned();
    }
    let (head, tail) = ((max - 1).div_ceil(2), (max - 1) / 2);
    let start: String = chars[..head].iter().collect();
    let end: String = chars[chars.len() - tail..].iter().collect();
    format!("{start}\u{2026}{end}")
}

/// The width of the short path column, in px: as wide as the longest text, at most 280.
pub fn path_column_px(longest_chars: usize) -> f32 {
    (longest_chars as f32 * CHAR_PX).min(PATH_MAX_PX)
}

/// The width of the popup in px, from its widest line: 420 to 1100.
pub fn popup_width(longest_line_chars: usize, path_px: f32) -> f32 {
    // Icon, path, number, the line, the Current tag, and the gaps and padding between them.
    let width = 12. + path_px + 30. + longest_line_chars as f32 * CHAR_PX + 70. + 6. * 8. + 16.;
    width.clamp(420., 1100.)
}

/// A run of a line with its style: the name bold, the typed text marked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub range: Range<usize>,
    pub bold: bool,
    pub marked: bool,
}

/// `text` cut where the style changes.
pub fn pieces(text: &str, bold: Option<Range<usize>>, marks: &[Range<usize>]) -> Vec<Piece> {
    let mut cuts = vec![0, text.len()];
    cuts.extend(bold.iter().flat_map(|bold| [bold.start, bold.end]));
    cuts.extend(marks.iter().flat_map(|mark| [mark.start, mark.end]));
    cuts.retain(|cut| text.is_char_boundary(*cut));
    cuts.sort_unstable();
    cuts.dedup();
    let inside = |outer: &Range<usize>, inner: &Range<usize>| {
        outer.start <= inner.start && inner.end <= outer.end
    };
    cuts.windows(2)
        .map(|cut| {
            let range = cut[0]..cut[1];
            Piece {
                bold: bold.as_ref().is_some_and(|bold| inside(bold, &range)),
                marked: marks.iter().any(|mark| inside(mark, &range)),
                range,
            }
        })
        .collect()
}

/// The text of a row as one `StyledText`: `bold` is the name, `typed` is marked.
fn line(text: &str, bold: Option<Range<usize>>, typed: &str, cx: &App) -> StyledText {
    let found = marks(text, typed);
    let mark_fill = cx.theme().colors().search_match_background;
    let styles = pieces(text, bold, &found)
        .into_iter()
        .filter(|piece| piece.bold || piece.marked)
        .map(|piece| {
            let style = HighlightStyle {
                font_weight: piece.bold.then_some(FontWeight::BOLD),
                background_color: piece.marked.then_some(mark_fill),
                ..Default::default()
            };
            (piece.range, style)
        });
    StyledText::new(text.to_owned()).with_highlights(styles)
}

/// The colours of a row: the text, the muted text, and the fill behind a selected row. A selected
/// row is the context menu's lit row, the accent fill with the menu's surface colour on it.
struct Tones {
    text: Hsla,
    muted: Hsla,
    fill: Option<Hsla>,
}

fn tones(selected: bool, cx: &App) -> Tones {
    let colors = cx.theme().colors();
    if selected {
        return Tones {
            text: colors.elevated_surface_background,
            muted: colors.elevated_surface_background,
            fill: Some(colors.text_accent),
        };
    }
    Tones {
        text: colors.text,
        muted: colors.text_muted,
        fill: None,
    }
}

/// The frame of a row: 24 px high, inset and rounded when selected.
fn frame(tones: &Tones) -> Div {
    h_flex()
        .w_full()
        .h(rems_from_px(ROW_HEIGHT))
        .px(rems_from_px(12_f32))
        .gap(rems_from_px(8_f32))
        .text_size(rems_from_px(12_f32))
        .text_color(tones.text)
        .when_some(tones.fill, |row, fill| {
            row.bg(fill).rounded(rems_from_px(6_f32))
        })
}

/// The tag at the right end of the row the command came from.
fn current_tag(tones: &Tones, selected: bool, cx: &App) -> Div {
    let colors = cx.theme().colors();
    let edge = if selected {
        tones.text
    } else {
        colors.border_variant
    };
    let fill = if selected {
        None
    } else {
        Some(colors.element_background)
    };
    div()
        .flex_none()
        .flex()
        .items_center()
        .h(rems_from_px(16_f32))
        .px(rems_from_px(5_f32))
        .rounded(rems_from_px(4_f32))
        .border_1()
        .border_color(edge)
        .when_some(fill, |tag, fill| tag.bg(fill))
        .text_size(rems_from_px(10_f32))
        .text_color(tones.muted)
        .child("Current")
}

/// How a row is drawn: the typed text to mark and the width of the path column.
pub struct RowLook<'a> {
    pub typed: &'a str,
    pub path_px: f32,
}

/// A usage: file icon, short path, line number, the line with the name in bold, and Current.
pub fn usage_row(row: &UsageRow, look: &RowLook, selected: bool, cx: &App) -> Div {
    let tones = tones(selected, cx);
    let cells = |text: &str| middle_cut(text, (PATH_MAX_PX / CHAR_PX) as usize);
    let path = cells(&short_path(&row.place.path));
    let number = (row.place.row + 1).to_string();
    let name = byte_range(&row.line_text, row.range);
    frame(&tones)
        .child(file_icon(&row.place.path, cx))
        .child(
            div()
                .flex_none()
                .w(rems_from_px(look.path_px))
                .overflow_hidden()
                .whitespace_nowrap()
                .child(line(&path, None, look.typed, cx)),
        )
        .child(
            div()
                .flex_none()
                .min_w(rems_from_px(24_f32))
                .text_color(tones.muted)
                .child(line(&number, None, look.typed, cx)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(line(&row.line_text, Some(name), look.typed, cx)),
        )
        .when(row.current, |row| {
            row.child(current_tag(&tones, selected, cx))
        })
}

/// The icon of a declaration kind: Lucide shapes the app already bundles.
fn kind_icon(kind: &str) -> &'static str {
    match kind {
        "class" => "diamond",
        "function" | "method" => "braces",
        _ => "circle-dot",
    }
}

/// A declaration of Choose Declaration: kind icon (the file icon for a file), the name in the code
/// font, then muted ` (Container …/folder)`.
pub fn declaration_row(row: &DeclRow, look: &RowLook, selected: bool, cx: &App) -> Div {
    let tones = tones(selected, cx);
    let icon: AnyElement = if row.kind == "file" {
        file_icon(&row.place.path, cx).into_any_element()
    } else {
        Icon::from_path(icon_path(kind_icon(&row.kind)))
            .size(IconSize::XSmall)
            .color(Color::Custom(tones.text))
            .into_any_element()
    };
    let folder = folder_text(&row.place.path);
    let place = [row.container.clone().unwrap_or_default(), folder]
        .iter()
        .filter(|part| !part.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join(" ");
    let family = theme::theme_settings(cx).buffer_font.family.clone();
    frame(&tones)
        .font_family(family)
        .child(icon)
        .child(
            div()
                .flex_none()
                .child(line(&row.name, None, look.typed, cx)),
        )
        .when(!place.is_empty(), |line_row| {
            line_row.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_color(tones.muted)
                    .child(line(&format!("({place})"), None, look.typed, cx)),
            )
        })
}

/// A row that is not a result: "Searching…", the time-out note, "more usages" (bold, and it can
/// be selected).
pub fn note_row(text: &str, bold: bool, selected: bool, cx: &App) -> Div {
    let tones = tones(selected, cx);
    let muted = if selected || bold {
        tones.text
    } else {
        tones.muted
    };
    frame(&tones)
        .text_color(muted)
        .when(bold, |row| row.font_weight(FontWeight::BOLD))
        .child(text.to_owned())
}

#[cfg(test)]
#[path = "usages_rows_tests.rs"]
mod tests;
