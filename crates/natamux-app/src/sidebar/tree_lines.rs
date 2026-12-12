//! Which lines of the sidebar list changed, so the list measures only those again, and what a
//! change of the dashboard asks of the tree.

use gpui::{ListOffset, ListState, px};
use serde_json::Value;

use crate::app::dashboard::Dashboard;
use crate::app::dashboard_data::{Changed, Part, Seen};
use crate::app::theme_catalog::ThemeNames;
use crate::sidebar::tree_model::{Line, TreeModel};

/// Rows laid out above and below the visible ones, so a scroll does not show them late.
pub(super) const OVERDRAW: f32 = 200.;

/// Frames a centre may take; the list's start can stop it short of the target.
const CENTRE_STEPS: u8 = 8;

/// What the tree builds from: the lines and the terminals each row reads.
const MODEL_PARTS: &[Part] = &[Part::Tasks, Part::Repos, Part::Terminals, Part::View];

/// What a change of the dashboard asks of the tree.
pub(super) struct TreeNews {
    /// The lines are built again.
    pub(super) build: bool,
    /// The rows read the dashboard again and the tree draws.
    pub(super) draw: bool,
    /// Every row is measured again.
    pub(super) measure: bool,
    /// The task that just became the open one: its card takes the tab stop (T-0436).
    pub(super) opened: Option<String>,
    /// A notification or the list shown again asks to show the open task's card (T-0444).
    pub(super) reveal: bool,
}

/// The tree shows neither the selection nor a panel width, so a key move in the table and a
/// drag of a panel edge ask nothing of it. The list measures its rows again by itself when its
/// width changes.
///
/// `switch`: the open task is the only height input that moved, so a bump of View asks for no
/// full measure (`Heights`).
pub(super) fn tree_news(changed: &Changed, switch: bool) -> TreeNews {
    let build = changed.any_exact(MODEL_PARTS);
    TreeNews {
        build,
        // Cards also show the activity, the waiting boxes and the diff stat.
        draw: build || changed.any_exact(&[Part::Activity, Part::Events, Part::DiffStats]),
        // The waiting box and the blur change a card's height, not the lines.
        measure: changed.any_exact(&[Part::Events])
            || (changed.any_exact(&[Part::View]) && !switch),
        opened: None,
        reveal: false,
    }
}

/// What View holds that sets the height of a line, besides the lines themselves.
#[derive(Default, PartialEq)]
struct Look {
    blurred: Vec<String>,
    ids: bool,
    theme: String,
    themes: Option<ThemeNames>,
    ui_size: String,
    zoom: i32,
    font: Option<Value>,
}

/// The height inputs the tree saw at the last change of the dashboard.
#[derive(Default)]
pub(super) struct Heights {
    open: Option<String>,
    look: Look,
    /// The last `Dashboard.reveal_request` seen.
    reveal: u64,
    /// Lines measured again, for the tests.
    #[cfg(test)]
    pub(super) measured: usize,
}

/// The tree follows a change of the dashboard: measures the lines that may have changed height
/// and says what else to do. A task switch measures only the old and the new open task's
/// lines: a line whose card opened or closed was changed in the model, and the list measures it
/// again by itself.
pub(super) fn follow(
    heights: &mut Heights,
    seen: &mut Seen,
    dashboard: &Dashboard,
    list: &ListState,
    model: Option<&TreeModel>,
) -> TreeNews {
    let view = dashboard.view();
    let open = dashboard.open_task.clone();
    let look = Look {
        blurred: view.blurred.clone(),
        ids: view.sidebar_ids,
        theme: view.theme.clone(),
        themes: Some(view.themes),
        ui_size: view.ui_size.clone(),
        zoom: view.zoom_level,
        font: view.terminal_font.clone(),
    };
    let opened = open.clone().filter(|_| heights.open != open);
    let switch = heights.open != open && heights.look == look;
    let was = std::mem::replace(&mut heights.open, open);
    heights.look = look;
    let mut news = tree_news(&seen.take(&dashboard.data.gens), switch);
    news.opened = opened;
    news.reveal = std::mem::replace(&mut heights.reveal, dashboard.reveal_request)
        != dashboard.reveal_request;
    let measured = if news.measure {
        let all = list.item_count();
        list.remeasure_items(0..all);
        all
    } else if switch {
        measure_switch(list, model, was.as_deref(), heights.open.as_deref())
    } else {
        0
    };
    #[cfg(test)]
    {
        heights.measured += measured;
    }
    #[cfg(not(test))]
    let _ = measured;
    news
}

/// Measures again the lines of the old and the new open task, by the model the list was built
/// from. Returns how many.
fn measure_switch(
    list: &ListState,
    model: Option<&TreeModel>,
    was: Option<&str>,
    now: Option<&str>,
) -> usize {
    let Some(model) = model else {
        return 0;
    };
    let mut lines: Vec<usize> = [was, now]
        .into_iter()
        .flatten()
        .filter_map(|id| model.line_of(&format!("task:{id}")))
        .collect();
    lines.sort_unstable();
    lines.dedup();
    for &line in &lines {
        list.remeasure_items(line..line + 1);
    }
    lines.len()
}

#[derive(Debug, PartialEq)]
pub(super) enum LinesChange {
    Same,
    /// The same count, with these lines changed.
    Range(std::ops::Range<usize>),
    Count,
}

/// Which lines of the list to measure again.
pub(super) fn changed_lines(old: &[Line], new: &[Line]) -> LinesChange {
    if old.len() != new.len() {
        return LinesChange::Count;
    }
    let differs = |(a, b): (&Line, &Line)| a != b;
    let Some(first) = old.iter().zip(new).position(differs) else {
        return LinesChange::Same;
    };
    let last = old.iter().zip(new).rposition(differs).unwrap_or(first);
    LinesChange::Range(first..last + 1)
}

/// The tab stop after task `opened` opened. A task with no line (the filter hides it) changes
/// nothing.
pub(super) fn stop_on_open(
    model: &TreeModel,
    opened: Option<String>,
    active: Option<String>,
) -> Option<String> {
    match opened {
        Some(id) if model.line_of(&format!("task:{id}")).is_some() => {
            Some(stop_after_open(active, &id))
        }
        _ => active,
    }
}

/// Showing the open card after a reveal, one step per frame: the list must lay a line out
/// before it knows where the line is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Centre {
    /// The build has the card's line: check where the last layout put it.
    Check(usize),
    /// The line was scrolled to the top: centre it once it is measured, `u8` frames left.
    Scrolled(usize, u8),
}

/// One step of `Centre`, run before the tree draws. Returns the next step; None: done.
pub(super) fn centre_step(list: &ListState, centre: Centre) -> Option<Centre> {
    let view = list.viewport_bounds();
    let height = f32::from(view.size.height);
    match centre {
        Centre::Check(line) => {
            let inside = list.bounds_for_item(line).is_some_and(|card| {
                let top = f32::from(card.top() - view.top());
                fully_inside(top, f32::from(card.size.height), height)
            });
            if inside {
                return None;
            }
            // The card is not laid out or cut off: from a known place, so its height is known.
            list.scroll_to(ListOffset {
                item_ix: line,
                offset_in_item: px(0.),
            });
            Some(Centre::Scrolled(line, CENTRE_STEPS))
        }
        Centre::Scrolled(line, left) => {
            let card = list.bounds_for_item(line)?;
            let top = f32::from(card.top() - view.top());
            let delta = centre_delta(top, f32::from(card.size.height), height);
            // Lines not laid out yet count 0 px, so one move up goes only as far as the
            // overdraw the last layout measured.
            let step = delta.max(-OVERDRAW);
            if step.abs() < 1. {
                return None;
            }
            list.scroll_by(px(step));
            (step != delta && left > 1).then_some(Centre::Scrolled(line, left - 1))
        }
    }
}

/// A card `top` below the view's top and `height` tall is all inside a view `view` tall.
pub(super) fn fully_inside(top: f32, height: f32, view: f32) -> bool {
    top >= 0. && top + height <= view
}

/// How far to scroll down so the card's centre is at the view's centre. A card taller than the
/// view goes to the top. The list clamps it at its start and end.
pub(super) fn centre_delta(top: f32, height: f32, view: f32) -> f32 {
    top - ((view - height) / 2.).max(0.)
}

/// The tree's tab stop after task `id` opened: a row of that task keeps it, else its card takes
/// it, so the focus ring does not stay on a card opened before.
pub(super) fn stop_after_open(active: Option<String>, id: &str) -> String {
    let card = format!("task:{id}");
    let row_prefix = format!("agent:{id}:");
    active
        .filter(|key| *key == card || key.starts_with(&row_prefix))
        .unwrap_or(card)
}

#[cfg(test)]
#[path = "tree_lines_tests.rs"]
mod tests;
