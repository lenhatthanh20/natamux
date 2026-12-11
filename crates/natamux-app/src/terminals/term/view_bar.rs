//! The scrollbar of a terminal view: thumb press and drag, and how much of it shows.

use gpui::{Bounds, Pixels, Point};
use ui::prelude::*;

use super::{Laid, TermView};
use crate::terminals::term::scrollbar::{self, Show};

impl TermView {
    /// A left press on the thumb starts its drag; one elsewhere in the track moves the thumb's
    /// middle to the pointer, with no drag.
    pub(super) fn bar_press(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let Some(laid) = self.laid else {
            return false;
        };
        let Some(thumb) = laid.thumb else {
            return false;
        };
        if Self::show_scrollbar(cx) == Show::Never || !laid.track.contains(&position) {
            return false;
        }
        if thumb.contains(&position) {
            self.bar.grab = Some(position.y - thumb.top());
            return true;
        }
        self.scroll_bar_to(laid, thumb, position.y - thumb.size.height / 2., cx);
        true
    }

    /// The thumb follows a drag; else the pointer may hover it.
    pub(super) fn bar_move(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let Some(laid) = self.laid else {
            return false;
        };
        // A hidden thumb is hovered too, and that shows it.
        let hovered = Self::show_scrollbar(cx) != Show::Never
            && laid.thumb.is_some_and(|thumb| thumb.contains(&position));
        if hovered != self.bar.hovered {
            // A thumb the pointer leaves stays for a moment, then fades.
            if !hovered {
                self.show_bar(cx);
            }
            self.bar.hovered = hovered;
            cx.notify();
        }
        let (Some(grab), Some(thumb)) = (self.bar.grab, laid.thumb) else {
            return false;
        };
        self.scroll_bar_to(laid, thumb, position.y - grab, cx);
        true
    }

    /// Scrolls so the thumb's top is at `top`.
    fn scroll_bar_to(
        &mut self,
        laid: Laid,
        thumb: Bounds<Pixels>,
        top: Pixels,
        cx: &mut Context<Self>,
    ) {
        let content = self.model.read(cx).last_content();
        let (total, screen, now) = (
            content.total_lines,
            content.screen_lines,
            content.display_offset,
        );
        let wanted = scrollbar::offset_at(laid.track, thumb.size.height, top, total, screen);
        self.model.update(cx, |model, _| {
            if wanted > now {
                model.scroll_up_by(wanted - now);
            } else if wanted < now {
                model.scroll_down_by(now - wanted);
            }
        });
        self.show_bar(cx);
        cx.notify();
    }

    /// How much of the scrollbar shows now.
    pub(crate) fn bar_alpha(&self, cx: &App) -> f32 {
        match Self::show_scrollbar(cx) {
            Show::Never => 0.,
            Show::Always => 1.,
            Show::Auto if self.bar.grab.is_some() || self.bar.hovered => 1.,
            Show::Auto => self.bar.shown_at.map_or(0., |at| {
                let now = cx.background_executor().now();
                scrollbar::auto_alpha(now.saturating_duration_since(at))
            }),
        }
    }

    /// Whether the scrollbar shows in or fades out now, so frames must keep coming.
    pub(in crate::terminals::term) fn bar_fading(&self, cx: &App) -> bool {
        Self::show_scrollbar(cx) == Show::Auto
            && self.bar.grab.is_none()
            && !self.bar.hovered
            && self.bar.shown_at.is_some_and(|at| {
                let now = cx.background_executor().now();
                scrollbar::auto_fading(now.saturating_duration_since(at))
            })
    }
}
