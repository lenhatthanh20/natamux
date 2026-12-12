//! The Mod+hover hint of a code view (T-0443): the pointer rests 150 ms on a word with Mod held,
//! the owner is asked once (`TextEvent::HoverLookup`), and its answer shows above the name in the
//! tooltip's look. This file holds the timer state, the placement rule and the element.

use std::ops::Range;
use std::time::Duration;

use gpui::{
    Anchor, AnyElement, App, Context, PathBuilder, Pixels, SharedString, Task, anchored, canvas,
    deferred, div, point, px,
};
use theme::ActiveTheme;
use ui::prelude::*;

use super::code_jump::NameAnchor;
use super::text_box::TextEvent;
use super::text_input::TextInput;
use crate::app::appearance::Appearance;

/// The pointer rests this long on a word before the lookup runs.
pub(super) const REST: Duration = Duration::from_millis(150);
/// The hint box is one line this high.
const HEIGHT: Pixels = px(26.);
const ARROW_WIDTH: Pixels = px(10.);
const ARROW_HEIGHT: Pixels = px(5.);
/// The arrow's distance from the hint's left edge.
const ARROW_INSET: Pixels = px(8.);
/// Between the arrow's tip and the name's line.
const GAP: Pixels = px(1.);
const MAX_WIDTH: Pixels = px(720.);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Placement {
    Above,
    Below,
}

/// Above the name when the window has room over its line for the hint and its arrow, else under.
pub(super) fn placement(line_top: Pixels) -> Placement {
    if line_top >= HEIGHT + ARROW_HEIGHT + GAP {
        Placement::Above
    } else {
        Placement::Below
    }
}

/// The hint as shown.
#[derive(Clone)]
struct Shown {
    text: SharedString,
    anchor: NameAnchor,
}

/// What the hover of a code view knows: the word it waits for or has asked about, and the hint.
#[derive(Default)]
pub(super) struct Hover {
    word: Option<Range<usize>>,
    asked: bool,
    shown: Option<Shown>,
    /// The answers of this Mod hold, per word: leaving a word and coming back asks nothing.
    kept: Vec<(Range<usize>, Option<Shown>)>,
    _timer: Option<Task<()>>,
}

impl Hover {
    /// The link is now `link`, Mod is held or not. True: it is a new word, so the rest timer
    /// starts. A word answered in this Mod hold shows its kept answer and starts nothing.
    pub(super) fn retarget(&mut self, link: Option<&Range<usize>>, mod_held: bool) -> bool {
        if !mod_held {
            self.kept.clear();
        }
        if self.word.as_ref() == link {
            return false;
        }
        self.forget_word();
        self.word = link.cloned();
        let Some(link) = link else {
            return false;
        };
        let Some((_, answer)) = self.kept.iter().find(|(word, _)| word == link) else {
            return true;
        };
        self.shown = answer.clone();
        self.asked = true;
        false
    }

    /// The hint goes away and the word and the kept answers are forgotten: a key, a scroll, a
    /// click or an edit.
    pub(super) fn drop_hint(&mut self) {
        self.kept.clear();
        self.forget_word();
    }

    fn forget_word(&mut self) {
        self.word = None;
        self.asked = false;
        self.shown = None;
        self._timer = None;
    }

    /// The timer of `word` ran out. True: ask the owner, once.
    pub(super) fn rested(&mut self, word: &Range<usize>) -> bool {
        if self.word.as_ref() != Some(word) || self.asked {
            return false;
        }
        self.asked = true;
        true
    }

    /// The owner's answer for the link `link`; None or no anchor shows nothing.
    pub(super) fn show(
        &mut self,
        link: &Range<usize>,
        text: Option<String>,
        anchor: Option<NameAnchor>,
    ) {
        self.word = Some(link.clone());
        self.asked = true;
        self.shown = text.zip(anchor).map(|(text, anchor)| Shown {
            text: text.into(),
            anchor,
        });
        self.kept.retain(|(word, _)| word != link);
        self.kept.push((link.clone(), self.shown.clone()));
    }

    #[cfg(test)]
    pub(super) fn is_shown(&self) -> bool {
        self.shown.is_some()
    }
}

impl TextInput {
    /// The link may have changed: start the rest timer for a new word, drop the hint of an old one.
    pub(super) fn watch_rest(&mut self, mod_held: bool, cx: &mut Context<Self>) {
        let Some(code) = self.code.as_mut() else {
            return;
        };
        if !code.hover.retarget(code.link.as_ref(), mod_held) {
            return;
        }
        let Some(word) = code.link.clone() else {
            return;
        };
        code.hover._timer = Some(cx.spawn(async move |input, cx| {
            cx.background_executor().timer(REST).await;
            input.update(cx, |input, cx| input.rested(&word, cx)).ok();
        }));
    }

    fn rested(&mut self, word: &Range<usize>, cx: &mut Context<Self>) {
        let asked = self
            .code
            .as_mut()
            .is_some_and(|code| code.hover.rested(word));
        if asked {
            cx.emit(TextEvent::HoverLookup(word.start));
        }
    }

    /// The owner's answer: the hint over the link, when the link is still the word at `at`.
    pub(super) fn set_hint(&mut self, at: usize, text: Option<String>, cx: &mut Context<Self>) {
        let link = self
            .code
            .as_ref()
            .and_then(|code| code.link.clone())
            .filter(|link| link.start <= at && at <= link.end);
        let Some(link) = link else {
            return;
        };
        let anchor = self.name_anchor(link.clone());
        if let Some(code) = self.code.as_mut() {
            code.hover.show(&link, text, anchor);
        }
        cx.notify();
    }

    /// The open hint, over everything at the name.
    pub(super) fn hint_element(&self, cx: &App) -> Option<AnyElement> {
        let shown = self.code.as_ref()?.hover.shown.as_ref()?;
        let colors = cx.theme().colors();
        let (fill, rim, text_color) = (
            colors.elevated_surface_background,
            colors.border,
            colors.text,
        );
        let above = placement(shown.anchor.above.y) == Placement::Above;
        let mut body = div()
            .h(HEIGHT)
            .max_w(MAX_WIDTH)
            .px_2()
            .flex()
            .items_center()
            .truncate()
            .rounded_md()
            .border_1()
            .border_color(rim)
            .bg(fill)
            .text_color(text_color)
            .elevation_2(cx)
            .child(shown.text.clone());
        if let Some(look) = cx.try_global::<Appearance>() {
            body = body
                .font_family(look.buffer_font.family.clone())
                .text_size(look.buffer_font_size);
        }
        let arrow = arrow(above, fill, rim);
        let (column, position, anchor) = if above {
            (
                div().flex().flex_col().child(body).child(arrow),
                shown.anchor.above - point(px(0.), GAP),
                Anchor::BottomLeft,
            )
        } else {
            (
                div().flex().flex_col().child(arrow).child(body),
                shown.anchor.below + point(px(0.), GAP),
                Anchor::TopLeft,
            )
        };
        Some(
            deferred(anchored().position(position).anchor(anchor).child(column))
                .with_priority(1)
                .into_any_element(),
        )
    }
}

/// The small triangle that points at the name: down under a hint above, up over one below.
fn arrow(down: bool, fill: gpui::Hsla, rim: gpui::Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let (left, right) = (bounds.left(), bounds.left() + ARROW_WIDTH);
            let middle = bounds.left() + ARROW_WIDTH / 2.;
            let (base, tip) = if down {
                (bounds.top(), bounds.bottom())
            } else {
                (bounds.bottom(), bounds.top())
            };
            let mut shape = PathBuilder::fill();
            shape.move_to(point(left, base));
            shape.line_to(point(middle, tip));
            shape.line_to(point(right, base));
            shape.close();
            if let Ok(shape) = shape.build() {
                window.paint_path(shape, fill);
            }
            let mut edges = PathBuilder::stroke(px(1.));
            edges.move_to(point(left, base));
            edges.line_to(point(middle, tip));
            edges.line_to(point(right, base));
            if let Ok(edges) = edges.build() {
                window.paint_path(edges, rim);
            }
        },
    )
    .w(ARROW_WIDTH)
    .h(ARROW_HEIGHT)
    .ml(ARROW_INSET)
}

#[cfg(test)]
#[path = "code_hint_tests.rs"]
mod tests;
