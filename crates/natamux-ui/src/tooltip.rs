//! Tooltips: a raised card with a line of text, drawn a little below and right of the pointer.

use std::borrow::Borrow;
use std::time::{Duration, Instant};

use gpui::{
    AnyView, App, AppContext, Context, Div, Global, InteractiveElement, IntoElement,
    MouseDownEvent, ParentElement, Render, SharedString, Styled, Window, div,
};
use theme::ActiveTheme;

use crate::spacing::{h_flex, rems_from_px, v_flex};
use crate::traits::StyledExt;

/// A tooltip is due half a second after the pointer rests. A press in that wait often opens a
/// menu or a dialog under the pointer: a tooltip that came up now would cover it.
const QUIET_AFTER_PRESS: Duration = Duration::from_millis(800);

/// When the mouse was last pressed in the window; the app's root notes it.
struct LastPress(Instant);

impl Global for LastPress {}

/// The window's root calls this on every mouse press.
pub fn note_press(cx: &mut App) {
    cx.set_global(LastPress(Instant::now()));
}

/// A tooltip that is drawn for the first time now must stay hidden.
pub fn pressed_just_now(cx: &App) -> bool {
    quiet(
        cx.try_global::<LastPress>().map(|press| press.0),
        Instant::now(),
    )
}

fn quiet(last_press: Option<Instant>, now: Instant) -> bool {
    last_press.is_some_and(|at| now.saturating_duration_since(at) < QUIET_AFTER_PRESS)
}

/// A tooltip that shows one text. The app makes it with `Tooltip::text`.
pub struct Tooltip {
    title: SharedString,
    hidden: bool,
    drawn: bool,
}

impl Tooltip {
    /// The builder `.tooltip(...)` takes: each call opens a new tooltip with this text.
    pub fn text(title: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
        let title: SharedString = title.into();
        move |_, cx| {
            let title = title.clone();
            AnyView::from(cx.new(move |_| Tooltip {
                title,
                hidden: false,
                drawn: false,
            }))
        }
    }

    /// What the tooltip shows, for tests.
    pub fn title_text(&self) -> Option<SharedString> {
        Some(self.title.clone())
    }
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.drawn {
            self.drawn = true;
            self.hidden = pressed_just_now(cx);
        }
        // A press hides it for good: the click may open a menu or a dialog it would cover.
        if self.hidden {
            return div().into_any_element();
        }
        // Long text wraps at 288 px.
        let line = div().max_w_72().child(self.title.clone());
        let hide = cx.listener(|this, _: &MouseDownEvent, _, cx| {
            this.hidden = true;
            cx.notify();
        });
        tooltip_container(cx, move |card, _| card.child(h_flex().child(line)))
            .on_mouse_down_out(hide)
            .into_any_element()
    }
}

/// The card every tooltip sits in: raised, UI font, 14 px, the theme's text colour. It is set
/// 8 px right of and 10 px below the point the tooltip is placed at. `fill` adds the content.
pub fn tooltip_container<C>(cx: &mut C, fill: impl FnOnce(Div, &mut C) -> Div) -> Div
where
    C: AppContext + Borrow<App>,
{
    let card = {
        let app: &App = (*cx).borrow();
        let ui_font = theme::theme_settings(app).ui_font(app).clone();
        v_flex()
            .px_2()
            .py_1()
            .font(ui_font)
            .text_size(rems_from_px(14_f32))
            .text_color(app.theme().colors().text)
            .elevation_2(app)
    };
    let card = fill(card, cx);
    div().pt_2p5().pl_2().child(card)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The click that opens a menu must not let the button's tooltip come up over it.
    #[test]
    fn a_tooltip_stays_away_right_after_a_press() {
        let press = Instant::now();
        assert!(quiet(Some(press), press + Duration::from_millis(350)));
        assert!(!quiet(Some(press), press + Duration::from_secs(2)));
        assert!(!quiet(None, press));
    }
}
