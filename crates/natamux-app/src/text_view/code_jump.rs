//! Go to Definition in a code view (T-0434): the name under the caret or the pointer, what the
//! syntax says about it (`natamux_syntax::lookup`), the definitions the buffer itself holds
//! (unsaved edits count), and the Mod+hover link (underline, hand pointer). The daemon's index
//! answers for the other files (`files/definitions.rs`).

use std::ops::Range;

use gpui::{App, Bounds, Context, Modifiers, MouseDownEvent, Pixels, Point, Window, point, px};
use natamux_syntax::definitions::{Definition, Kind, definitions_named};
use natamux_syntax::lookup::{Lookup, Want, lookup_at};

use super::code_view::CodeView;
use super::element::Layout;
use super::text_box::TextEvent;
use super::text_input::TextInput;

/// What Go to Definition asks of the buffer at one place.
pub struct Jump {
    pub lookup: Lookup,
    /// The definitions of the buffer that fit, not the one the place is on.
    pub local: Vec<Definition>,
    /// The place is the name of a definition itself.
    pub on_definition: bool,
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
    let before = text.get(..at).unwrap_or(text);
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
    }
}

/// The definitions of the lookup's name that fit it, minus the one whose name holds `cursor`
/// (0-based row and column); and whether there was one.
pub(super) fn local_hits(
    defs: Vec<Definition>,
    lookup: &Lookup,
    cursor: (u32, u32),
) -> (Vec<Definition>, bool) {
    let mut on_definition = false;
    let hits = defs
        .into_iter()
        .filter(|def| def.name == lookup.name && fits(lookup.want, def.kind))
        .filter(|def| {
            let end = def.column + def.name.chars().count() as u32;
            let own = def.row == cursor.0 && def.column <= cursor.1 && cursor.1 <= end;
            on_definition |= own;
            !own
        })
        .collect();
    (hits, on_definition)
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
        let (Some(lang), Some(tree)) = (code.lang, code.tree()) else {
            let lookup = Lookup {
                name: text[word].to_owned(),
                want: Want::Any,
                class: None,
                self_class: None,
                call: None,
            };
            return Some(Jump {
                lookup,
                local: Vec::new(),
                on_definition: false,
            });
        };
        let lookup = lookup_at(lang, tree, text, at, word);
        let defs = definitions_named(lang, tree, text, &lookup.name);
        let (local, on_definition) = local_hits(defs, &lookup, row_column(text, at));
        Some(Jump {
            lookup,
            local,
            on_definition,
        })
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
