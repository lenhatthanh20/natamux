//! Go to Definition in a code view (T-0434): the name under the caret or the pointer, what the
//! syntax says about it (`natamux_syntax::lookup`), the definitions the buffer itself holds
//! (unsaved edits count), and the Mod+hover link (underline, hand pointer). The daemon's index
//! answers for the other files (`files/definitions.rs`). T-0443 adds the PHP variable answer, the
//! name's window place and the buffer text, for the usages popup and the hover hint.

use std::ops::Range;
use std::sync::Arc;

use gpui::{App, Bounds, Context, Modifiers, MouseDownEvent, Pixels, Point, Window, point, px};
use natamux_syntax::definitions::{Definition, Kind, definitions_named, signature_line};
use natamux_syntax::languages::Lang;
use natamux_syntax::lookup::{Lookup, Want, lookup_at};
use natamux_syntax::php_vars::{VarAnswer, VarPlace, variable_at};
use tree_sitter::Tree;

use super::code_view::CodeView;
use super::element::Layout;
use super::text_box::TextEvent;
use super::text_input::TextInput;

/// Where a name is, in window coordinates, so a popup or a hint can sit at it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NameAnchor {
    /// x: the start of the name; y: the bottom of its line.
    pub below: Point<Pixels>,
    /// x: the start of the name; y: the top of its line.
    pub above: Point<Pixels>,
}

/// One occurrence of a PHP variable, as a row of the usages popup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VarRow {
    pub row: u32,
    pub column: u32,
    /// The line without its leading white space.
    pub line_text: String,
    /// The name inside `line_text`, in chars.
    pub range: (u32, u32),
    /// The occurrence the place is on.
    pub current: bool,
}

/// What the buffer says about the PHP variable at a place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VarJump {
    pub name: String,
    pub is_param: bool,
    pub type_name: Option<String>,
    /// Row and column (0-based, chars) of the declaration.
    pub declaration: Option<(u32, u32)>,
    pub on_declaration: bool,
    /// The occurrences in the scope, in source order; a parameter's declaration is not one.
    pub rows: Vec<VarRow>,
}

/// What Go to Declaration or Usages asks of the buffer at one place.
pub struct Jump {
    pub lookup: Lookup,
    /// The definitions of the buffer that fit, not the one the place is on.
    pub local: Vec<Definition>,
    /// The place is the name of a definition itself.
    pub on_definition: bool,
    /// That definition.
    pub own: Option<Definition>,
    pub variable: Option<VarJump>,
    pub anchor: Option<NameAnchor>,
    /// Row and column (0-based, chars) of the start of the name.
    pub place: (u32, u32),
    /// The source line of the place's row, as a hint on a declaration shows it.
    pub line: String,
    /// The buffer text, for the hint lines of the local hits.
    pub text: Arc<str>,
}

/// The word around `at`: letters, digits, `_` and the chars `extra` (the language's
/// `word_chars`). A caret at either end of a word is in it.
pub(super) fn word_at(text: &str, at: usize, extra: &str) -> Option<Range<usize>> {
    let is_word = |c: char| c.is_alphanumeric() || c == '_' || extra.contains(c);
    if at > text.len() || !text.is_char_boundary(at) {
        return None;
    }
    let start = text[..at]
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_word(*c))
        .last()
        .map_or(at, |(index, _)| index);
    let end = text[at..]
        .char_indices()
        .take_while(|(_, c)| is_word(*c))
        .last()
        .map_or(at, |(index, c)| at + index + c.len_utf8());
    (start < end).then_some(start..end)
}

/// The 0-based row and the column in chars of byte `at`.
pub fn row_column(text: &str, at: usize) -> (u32, u32) {
    let mut end = at.min(text.len());
    // A stale offset inside a char: step back to the char start.
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let before = &text[..end];
    let line = before.rfind('\n').map_or(0, |found| found + 1);
    (
        before.matches('\n').count() as u32,
        before[line..].chars().count() as u32,
    )
}

/// Whether a definition of `kind` answers a lookup for `want`.
pub fn fits(want: Want, kind: Kind) -> bool {
    match want {
        Want::Any => true,
        Want::Class => kind == Kind::Class,
        Want::Function => kind == Kind::Function,
        Want::Method => kind == Kind::Method,
        Want::Callable => matches!(kind, Kind::Function | Kind::Method),
        Want::Const => kind == Kind::Const,
        Want::Property => kind == Kind::Property,
        Want::File => kind == Kind::File,
    }
}

/// The definitions of the lookup's name that fit it, minus the one whose name holds `cursor`
/// (0-based row and column); and that one.
pub(super) fn local_hits(
    defs: Vec<Definition>,
    lookup: &Lookup,
    cursor: (u32, u32),
) -> (Vec<Definition>, Option<Definition>) {
    let mut own_def = None;
    let hits = defs
        .into_iter()
        .filter(|def| def.name == lookup.name && fits(lookup.want, def.kind))
        .filter(|def| {
            let end = def.column + def.name.chars().count() as u32;
            let own = def.row == cursor.0 && def.column <= cursor.1 && cursor.1 <= end;
            if own && own_def.is_none() {
                own_def = Some(def.clone());
            }
            !own
        })
        .collect();
    (hits, own_def)
}

/// The anchor of a name whose rect in the text is `rect`, the text's origin in the window `origin`.
fn anchor_at(origin: Point<Pixels>, rect: Bounds<Pixels>) -> NameAnchor {
    let x = origin.x + rect.origin.x;
    NameAnchor {
        below: point(x, origin.y + rect.bottom()),
        above: point(x, origin.y + rect.origin.y),
    }
}

/// The occurrence `place` of a variable as a row: its line without leading white space.
fn var_row(text: &str, place: &VarPlace, at: usize) -> VarRow {
    let (row, column) = row_column(text, place.start);
    let line_start = text
        .get(..place.start)
        .and_then(|before| before.rfind('\n'))
        .map_or(0, |found| found + 1);
    let line_end = text
        .get(place.start..)
        .and_then(|rest| rest.find('\n'))
        .map_or(text.len(), |found| place.start + found);
    // A stale tree can give offsets off the text: such a row shows an empty line.
    let line = if text.is_char_boundary(place.start) {
        text.get(line_start..line_end).unwrap_or("")
    } else {
        ""
    }
    .trim_end_matches('\r');
    let kept = line.trim_start();
    let lead = line_start + (line.len() - kept.len());
    let before = text.get(lead..place.start).unwrap_or("").chars().count() as u32;
    let width = text
        .get(place.start..place.end)
        .unwrap_or("")
        .chars()
        .count() as u32;
    VarRow {
        row,
        column,
        line_text: kept.to_owned(),
        range: (before, before + width),
        current: place.start <= at && at <= place.end,
    }
}

/// The variable answer of the syntax, for the buffer `text` with the place at byte `at`.
pub(super) fn var_jump(answer: &VarAnswer, text: &str, at: usize) -> VarJump {
    let declaration = answer.declaration.as_ref();
    let rows = answer
        .occurrences
        .iter()
        .filter(|place| !(answer.is_param && declaration.is_some_and(|d| d.start == place.start)))
        .map(|place| var_row(text, place, at))
        .collect();
    VarJump {
        name: answer.name.clone(),
        is_param: answer.is_param,
        type_name: answer.type_name.clone(),
        declaration: declaration.map(|place| row_column(text, place.start)),
        on_declaration: declaration.is_some_and(|place| place.start <= at && at <= place.end),
        rows,
    }
}

/// The name only: no tree, so no local hits and no variable answer.
pub(super) fn bare_jump(text: Arc<str>, word: Range<usize>, anchor: Option<NameAnchor>) -> Jump {
    let place = row_column(&text, word.start);
    let lookup = Lookup {
        name: text[word].to_owned(),
        want: Want::Any,
        class: None,
        self_class: None,
        call: None,
        prop: None,
    };
    Jump {
        lookup,
        local: Vec::new(),
        on_definition: false,
        own: None,
        variable: None,
        anchor,
        place,
        line: signature_line(&text, place.0),
        text,
    }
}

/// The jump of the name `word` of `text`, whose caret or pointer is at byte `at`. `defs_of` gives
/// the definitions of the buffer for the lookup.
pub(super) fn tree_jump(
    (lang, tree): (&'static Lang, &Tree),
    text: Arc<str>,
    at: usize,
    word: Range<usize>,
    anchor: Option<NameAnchor>,
    defs_of: impl FnOnce(&Lookup) -> Vec<Definition>,
) -> Jump {
    let start = word.start;
    let lookup = lookup_at(lang, tree, &text, at, word);
    let (local, own) = local_hits(defs_of(&lookup), &lookup, row_column(&text, at));
    let variable = (lang.name == "PHP")
        .then(|| variable_at(tree, &text, at))
        .flatten()
        .map(|answer| var_jump(&answer, &text, at));
    let place = row_column(&text, start);
    Jump {
        lookup,
        local,
        on_definition: own.is_some(),
        own,
        variable,
        anchor,
        place,
        line: signature_line(&text, place.0),
        text,
    }
}

impl CodeView {
    /// Turns Go to Definition on for this view: Mod+click, Mod+hover. The owner handles the
    /// `TextEvent::GoToDefinition` that comes.
    pub fn set_jumps(&self, on: bool, cx: &mut App) {
        self.input_ref().update(cx, |input, _| {
            if let Some(code) = input.code.as_mut() {
                code.jump = on;
            }
        });
    }

    /// The lookup of the name at byte `at`, or at the caret. None: no word there. Without a
    /// parsed tree the lookup is the bare name, with no local hits.
    pub fn jump_at(&self, at: Option<usize>, cx: &App) -> Option<Jump> {
        let input = self.input_ref().read(cx);
        let text = input.model.text();
        let at = at.unwrap_or_else(|| input.model.head());
        let word = word_at(text, at, input.word_chars())?;
        let code = input.code.as_ref()?;
        let anchor = input.name_anchor(word.clone());
        let text: Arc<str> = Arc::from(text);
        let (Some(lang), Some(tree)) = (code.lang, code.tree()) else {
            return Some(bare_jump(text, word, anchor));
        };
        let buffer = text.clone();
        let defs_of = |lookup: &Lookup| definitions_named(lang, tree, &buffer, &lookup.name);
        Some(tree_jump((lang, tree), text, at, word, anchor, defs_of))
    }

    /// Shows `text` as the Mod+hover hint over the current link; None hides it. Ignored when
    /// the link is no longer the word at `at`.
    pub fn set_hint(&self, at: usize, text: Option<String>, cx: &mut App) {
        self.input_ref()
            .update(cx, |input, cx| input.set_hint(at, text, cx));
    }

    /// The caret's 0-based row and column in chars.
    pub fn caret_place(&self, cx: &App) -> (u32, u32) {
        let input = self.input_ref().read(cx);
        row_column(input.model.text(), input.model.head())
    }

    /// Underlines the first word `word` of the text, as Mod+hover does: for the shots.
    pub fn shot_link(&self, word: &str, cx: &mut App) {
        self.input_ref().update(cx, |input, cx| {
            let at = input.model.text().rfind(word);
            if let (Some(at), Some(code)) = (at, input.code.as_mut()) {
                code.link = Some(at..at + word.len());
                cx.notify();
            }
        });
    }
}

impl TextInput {
    fn jump_enabled(&self) -> bool {
        self.code
            .as_ref()
            .is_some_and(|code| code.jump && code.lang.is_some())
    }

    /// Go to Definition is on, and there is a word at `at`: the right-click menu offers it.
    pub(super) fn names_a_word(&self, at: usize) -> bool {
        self.jump_enabled()
            && self.jump_line(at)
            && word_at(self.model.text(), at, self.word_chars()).is_some()
    }

    /// The offset and the word under `position`, when the pointer is over its letters (not
    /// past the end of the line).
    fn word_under(
        &mut self,
        position: Point<Pixels>,
        window: &Window,
        cx: &App,
    ) -> Option<(usize, Range<usize>)> {
        let bounds = self
            .last_bounds
            .filter(|bounds| bounds.contains(&position))?;
        if self.in_gutter(position) {
            return None;
        }
        let (at, _) = self.index_at(position, window, cx)?;
        if !self.jump_line(at) {
            return None;
        }
        let range = word_at(self.model.text(), at, self.word_chars())?;
        let laid = self.layout(window, cx);
        let origin = bounds.origin + point(laid.inset, px(0.)) - self.scroll;
        let shown = self.to_display(range.start)..self.to_display(range.end);
        let over = laid
            .selection_rects(shown)
            .iter()
            .any(|rect| Bounds::new(rect.origin + origin, rect.size).contains(&position));
        over.then_some((at, range))
    }

    /// The pointer moved, or a modifier changed: with Mod held the word under the pointer is
    /// the link.
    pub(super) fn hover_link(
        &mut self,
        position: Point<Pixels>,
        modifiers: Modifiers,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if !self.jump_enabled() {
            return;
        }
        let link = if modifiers.secondary() {
            self.word_under(position, window, cx)
                .map(|(_, range)| range)
        } else {
            None
        };
        if let Some(code) = self.code.as_mut()
            && code.link != link
        {
            code.link = link;
            cx.notify();
        }
        self.watch_rest(modifiers.secondary(), cx);
    }

    /// Where the name `shown` (a range of the shown text) is in the window, from the last layout.
    pub(super) fn name_anchor(&self, shown: Range<usize>) -> Option<NameAnchor> {
        let bounds = self.last_bounds?;
        let laid = self.laid.as_ref()?;
        let origin = bounds.origin + point(laid.inset, px(0.)) - self.scroll;
        let range = self.to_display(shown.start)..self.to_display(shown.end);
        let rect = laid.selection_rects(range).into_iter().next()?;
        Some(anchor_at(origin, rect))
    }

    /// A Mod+click on a name: the caret goes there and the owner is told. False: not one.
    pub(super) fn jump_click(
        &mut self,
        event: &MouseDownEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let plain = event.click_count == 1 && !event.modifiers.shift && !event.modifiers.alt;
        if !self.jump_enabled() || !plain || !event.modifiers.secondary() {
            return false;
        }
        let Some((at, _)) = self.word_under(event.position, window, cx) else {
            return false;
        };
        self.model.move_to(at);
        self.changed(false, cx);
        cx.emit(TextEvent::GoToDefinition(at));
        true
    }

    /// The rects of the link, in window coordinates, for the paint.
    pub(super) fn link_rects(
        &self,
        laid: &Layout,
        origin: Point<Pixels>,
        near: Range<usize>,
    ) -> Vec<Bounds<Pixels>> {
        let Some(range) = self
            .code
            .as_ref()
            .and_then(|code| code.link.clone())
            .filter(|range| range.end <= self.model.text().len())
        else {
            return Vec::new();
        };
        let shown = self.to_display(range.start)..self.to_display(range.end);
        laid.selection_rects_in(shown, near)
            .into_iter()
            .map(|rect| Bounds::new(rect.origin + origin, rect.size))
            .collect()
    }
}

#[cfg(test)]
#[path = "code_jump_tests.rs"]
mod tests;
