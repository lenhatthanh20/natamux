//! The rail of the details panel (T-0183): the panel's views as icon buttons in a column at the
//! right edge of the window, as Zed's and VS Code's side bars. It stays while the panel is
//! closed, so a view is one click away; a click on the picked view of an open panel closes it
//! (`rail_click`). History covers main instead, and its icon toggles it (T-0351). Changes shows
//! the count of files to commit. Progress is the task's home view, so it stands out: the task's
//! agent icon (T-0395) with a dot in the task's state colour (T-0357). Thin lines part the
//! groups: Progress, the views with a key (Changes, History, Docs), the others (Files,
//! Details). "..." at the bottom is the task's menu, as in the panel's header over the list.

use gpui::{Entity, Subscription};
use natamux_proto::tasks::task::TaskState;
use ui::{ButtonLike, Tooltip, prelude::*};

use crate::agents::agent_choices::agent_label;
use crate::app::commands::shortcut_of;
use crate::app::dashboard::Dashboard;
use crate::app::dashboard_data::Part;
use crate::app::layout_mode::RAIL_WIDTH;
use crate::app::tab_rules::details_tabs;
use crate::app::view_rules::{DetailsView, WorkspaceTab};
use crate::components::agent_badge::AgentIcon;
use crate::components::chips::tip_with_keys;
use crate::components::colors::state_colors;
use crate::components::icons::icon_path;
use crate::components::motion;
use crate::components::motion_rules::{Moving, beat};
use crate::components::shape::ShapeKind;
use crate::git::commit_rules::tab_count_label;
use crate::sidebar::shell_rows::task_glyph_state;
use crate::tasks::details_panel::DetailsPanel;

const RAIL_ICON: f32 = 18.;
/// A square of `ButtonSize::Large`'s 32 px: Zed's square shape sizes the button from a custom
/// icon size and outgrew the rail, so its hover spilled into the panel.
const RAIL_BUTTON: f32 = 32.;
/// The state dot of Progress, and the ring that parts it from the icon.
const DOT: f32 = 7.;
const DOT_RING: f32 = 2.;
/// The dot's distance from the top and the right of the button.
const DOT_INSET: f32 = 3.;
/// The line between two groups of buttons.
const LINE_WIDTH: f32 = 20.;

/// A view's button: its id, Lucide icon (none for Progress, which shows the task's agent), name
/// and the command whose key the tooltip shows.
type ViewButton = (
    &'static str,
    Option<&'static str>,
    &'static str,
    Option<&'static str>,
);

fn view_button(view: DetailsView) -> ViewButton {
    match view {
        DetailsView::Progress => ("rail-progress", None, "Progress", Some("progress.show")),
        DetailsView::Changes => (
            "rail-changes",
            Some("git-compare"),
            "Changes",
            Some("tab.changes"),
        ),
        DetailsView::History => (
            "rail-history",
            Some("history"),
            "History",
            Some("tab.history"),
        ),
        DetailsView::Docs => ("rail-docs", Some("book-open"), "Docs", Some("tab.docs")),
        DetailsView::Files => (
            "rail-files",
            Some("folder-tree"),
            "Files",
            Some("files.show"),
        ),
        DetailsView::Details => ("rail-details", Some("info"), "Details", None),
    }
}

/// The group of a view: Progress, the views with a key (2 to 4), the views with none.
fn rail_group(view: DetailsView) -> u8 {
    match view {
        DetailsView::Progress => 0,
        DetailsView::Changes | DetailsView::History | DetailsView::Docs => 1,
        DetailsView::Files | DetailsView::Details => 2,
    }
}

/// A row of the rail: a view's button or the line between two groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RailItem {
    View(DetailsView),
    Line,
}

/// The shown views with a line wherever the group changes, so a hidden group leaves no line.
pub fn with_lines(views: &[DetailsView]) -> Vec<RailItem> {
    let mut items = Vec::with_capacity(views.len() + 2);
    let mut last = None;
    for &view in views {
        let group = rail_group(view);
        if last.is_some_and(|last| last != group) {
            items.push(RailItem::Line);
        }
        last = Some(group);
        items.push(RailItem::View(view));
    }
    items
}

/// The pill: History while main shows it, the other views while the open panel shows them.
pub fn rail_on(view: DetailsView, picked: Option<DetailsView>, main_history: bool) -> bool {
    if view == DetailsView::History {
        main_history
    } else {
        picked == Some(view)
    }
}

/// The Changes badge: the count of files to commit, only while there is one.
pub fn changes_badge(count: Option<usize>) -> Option<usize> {
    count.filter(|count| *count > 0)
}

/// The badge's text: from 1000 files a short "1k+", as "1000" wraps inside the 32 px button
/// (T-0341). The tooltip keeps the exact count.
pub fn badge_text(count: usize) -> String {
    if count < 1000 {
        count.to_string()
    } else {
        "1k+".to_owned()
    }
}

/// A view's tooltip: Changes adds its count, as the tab did ("Changes, 5 files to commit").
pub fn view_tip(label: &str, badge: Option<usize>) -> String {
    match badge {
        Some(count) => format!("{label}, {}", tab_count_label(count as u64)),
        None => label.to_owned(),
    }
}

/// The tooltip of Progress names the agent its icon shows, and the state, as the dot's colour
/// alone must not carry it.
pub fn progress_tip(label: &str, agent: Option<&str>, state: TaskState) -> String {
    format!(
        "{label} · {} · {}",
        agent_label(agent),
        ShapeKind::of(Some(state), false).label()
    )
}

pub struct DetailsRail {
    dashboard: Entity<Dashboard>,
    /// The panel: its "..." menu sits at the bottom of the rail.
    details: Entity<DetailsPanel>,
    _observe: Subscription,
}

impl DetailsRail {
    pub fn new(
        dashboard: Entity<Dashboard>,
        details: Entity<DetailsPanel>,
        cx: &mut Context<Self>,
    ) -> Self {
        // The task beside the workspace, the panel's view, and the "..." menu of its task.
        let observe = Dashboard::redraw_on(&dashboard, &[Part::Tasks, Part::View], cx);
        DetailsRail {
            dashboard,
            details,
            _observe: observe,
        }
    }

    fn button(
        &self,
        view: DetailsView,
        on: bool,
        count: Option<usize>,
        // The task's agent and state, for Progress only.
        progress: Option<(Option<&str>, TaskState)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (id, icon, label, command) = view_button(view);
        let keys = command.and_then(shortcut_of);
        let badge = changes_badge(count);
        let tip = match progress {
            Some((agent, state)) => progress_tip(label, agent, state),
            None => view_tip(label, badge),
        };
        let state = progress.map(|(_, state)| state);
        let dot = state.map(|state| {
            let tick = (state == TaskState::Running)
                .then(|| motion::frame(Moving::Beat, window, cx))
                .flatten();
            let colors = cx.theme().colors();
            let ring = if on {
                colors.ghost_element_selected
            } else {
                colors.panel_background
            };
            let color = state_colors(state, cx).fg.opacity(beat(tick).opacity);
            div()
                .absolute()
                .top(px(DOT_INSET - DOT_RING))
                .right(px(DOT_INSET - DOT_RING))
                .size(px(DOT + 2. * DOT_RING))
                .rounded_full()
                .bg(ring)
                .flex()
                .items_center()
                .justify_center()
                .child(div().size(px(DOT)).rounded_full().bg(color))
        });
        // A path icon or the agent's image, so a ButtonLike: IconButton takes only an IconName.
        let glyph = match icon {
            Some(icon) => Icon::from_path(icon_path(icon))
                .size(IconSize::Custom(rems_from_px(RAIL_ICON)))
                // Grey, not the accent: the pill alone shows the picked view (T-0171).
                .color(if on { Color::Default } else { Color::Muted })
                .into_any_element(),
            None => AgentIcon::new(progress.and_then(|(agent, _)| agent).map(str::to_owned))
                .size(RAIL_ICON)
                .fallback_color(Color::Default)
                .into_any_element(),
        };
        let button = ButtonLike::new(id)
            .size(ButtonSize::Large)
            .width(px(RAIL_BUTTON))
            .toggle_state(on)
            .aria_label(label)
            .child(glyph)
            .map(|button| match keys {
                Some(keys) => button.tooltip(tip_with_keys(tip, keys)),
                None => button.tooltip(Tooltip::text(tip)),
            })
            .on_click(cx.listener(move |rail, _, _, cx| {
                rail.dashboard
                    .update(cx, |dashboard, cx| dashboard.rail_pick(view, cx));
            }));
        let badge = badge.map(|count| {
            // At the button's outer corner, so it does not cover the icon.
            div()
                .absolute()
                .top(px(-3.))
                .right(px(-4.))
                .px_1()
                .rounded_full()
                .whitespace_nowrap()
                .bg(cx.theme().colors().element_background)
                .border_1()
                .border_color(cx.theme().colors().border)
                .child(
                    Label::new(badge_text(count))
                        .size(LabelSize::XSmall)
                        .color(Color::Warning),
                )
        });
        div()
            .relative()
            .child(button)
            .children(dot)
            .children(badge)
            .into_any_element()
    }
}

impl Render for DetailsRail {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dashboard = self.dashboard.read(cx);
        let Some(task) = dashboard.details_task() else {
            return div().into_any_element();
        };
        let views = details_tabs(
            task.workspace.is_some(),
            dashboard.details_beside_workspace(),
        );
        let picked = dashboard
            .details_shown()
            .then(|| dashboard.details_view_now());
        let main_history = dashboard.shown_workspace_tab() == WorkspaceTab::History;
        let count = dashboard.open_changes_of(&task.id);
        // shortcut: the rail has no terminal rows, so an agent that works only in a side
        // terminal does not show as Running here; pass the rows when that matters.
        let state = task_glyph_state(task, &[]);
        let agent = task.agent.clone();
        let line_color = cx.theme().colors().border;
        let buttons: Vec<AnyElement> = with_lines(&views)
            .into_iter()
            .map(|item| match item {
                RailItem::Line => div()
                    .flex_none()
                    .w(px(LINE_WIDTH))
                    .h(px(1.))
                    .my_0p5()
                    .bg(line_color)
                    .into_any_element(),
                RailItem::View(view) => {
                    let count = (view == DetailsView::Changes).then_some(count).flatten();
                    let on = rail_on(view, picked, main_history);
                    let progress =
                        (view == DetailsView::Progress).then_some((agent.as_deref(), state));
                    self.button(view, on, count, progress, window, cx)
                }
            })
            .collect();
        let more = self
            .details
            .update(cx, |panel, cx| panel.rail_more_button(cx));
        let colors = cx.theme().colors();
        v_flex()
            .id("details-rail")
            .w(px(RAIL_WIDTH))
            .h_full()
            .flex_none()
            .overflow_hidden()
            .items_center()
            .gap_1p5()
            .py_1p5()
            .bg(colors.panel_background)
            .border_l_1()
            .border_color(colors.border)
            .children(buttons)
            .child(div().flex_1())
            .children(more)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_history_pill_follows_main_the_others_the_panel() {
        use DetailsView::*;
        assert!(rail_on(History, None, true));
        assert!(!rail_on(History, Some(Progress), false));
        assert!(rail_on(Changes, Some(Changes), true));
        assert!(!rail_on(Changes, None, false));
        assert!(!rail_on(Progress, None, true));
    }

    #[test]
    fn says_the_agent_and_the_state_in_the_tooltip_of_progress() {
        assert_eq!(
            progress_tip("Progress", Some("claude-code"), TaskState::Running),
            "Progress · Claude Code · Running"
        );
        assert_eq!(
            progress_tip("Progress", Some("codex"), TaskState::NeedsInput),
            "Progress · Codex · Needs input"
        );
        assert_eq!(
            progress_tip("Progress", None, TaskState::Done),
            "Progress · No agent · Done"
        );
    }

    #[test]
    fn parts_the_groups_with_one_line_each() {
        use DetailsView::*;
        use RailItem::{Line, View};
        let all = [Progress, Changes, History, Docs, Files, Details];
        assert_eq!(
            with_lines(&all),
            vec![
                View(Progress),
                Line,
                View(Changes),
                View(History),
                View(Docs),
                Line,
                View(Files),
                View(Details),
            ]
        );
        // Beside the list the keyed views are hidden: one line, not two.
        assert_eq!(
            with_lines(&[Progress, Files, Details]),
            vec![View(Progress), Line, View(Files), View(Details)]
        );
        assert_eq!(
            with_lines(&[Progress, Details]),
            vec![View(Progress), Line, View(Details)]
        );
        assert_eq!(with_lines(&[Progress]), vec![View(Progress)]);
        assert_eq!(with_lines(&[]), vec![]);
    }

    #[test]
    fn progress_shows_the_agent_and_the_others_a_lucide_icon_that_ships() {
        use DetailsView::*;
        assert_eq!(view_button(Progress).1, None);
        for view in [Changes, History, Docs, Files, Details] {
            let Some(icon) = view_button(view).1 else {
                panic!("{view:?} has no icon");
            };
            let path = icon_path(icon);
            assert!(crate::app::asset_table::find(&path).is_some(), "{path}");
        }
    }

    #[test]
    fn shows_the_changes_badge_only_while_files_wait_to_be_committed() {
        assert_eq!(changes_badge(None), None);
        assert_eq!(changes_badge(Some(0)), None);
        assert_eq!(changes_badge(Some(1)), Some(1));
        assert_eq!(changes_badge(Some(57)), Some(57));
    }

    #[test]
    fn shortens_the_changes_badge_from_1000_files() {
        assert_eq!(badge_text(1), "1");
        assert_eq!(badge_text(999), "999");
        assert_eq!(badge_text(1000), "1k+");
        assert_eq!(badge_text(12345), "1k+");
    }

    #[test]
    fn says_the_count_in_the_tooltip_of_changes() {
        assert_eq!(view_tip("Changes", Some(1)), "Changes, 1 file to commit");
        assert_eq!(view_tip("Changes", Some(57)), "Changes, 57 files to commit");
        assert_eq!(
            view_tip("Changes", Some(1000)),
            "Changes, 1000 files to commit"
        );
        assert_eq!(view_tip("History", None), "History");
    }
}
