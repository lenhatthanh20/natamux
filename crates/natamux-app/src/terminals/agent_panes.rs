//! The Agents grid (docs/ui-spec.md 4.23, `features/terminals/AgentPanes.tsx`): Terminal 1 of
//! many tasks, the same terminal as in each task's workspace. By default the tasks whose agents
//! work or wait; once the user adds or closes a pane, their own list (kept in `view.json`).
//! Closing a pane leaves its agent running.

use std::borrow::Borrow;
use std::collections::BTreeSet;
use std::rc::Rc;

use gpui::{ClickEvent, Entity, Focusable, FontWeight, Pixels, Point, Subscription};
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_proto::terminals::list::TerminalList;
use ui::{ButtonLike, ContextMenu, Tooltip, prelude::*};

use super::file_links::connect_files;
use super::pane_facts::{agent_lanes, restoring_label};
use super::pane_grid::grid_rows;
use super::pane_header::{PaneHeader, PaneTitle};
use super::pane_rules::{
    GridFacts, MAX_PANES, PANE_LAYOUTS, PaneLayout, agent_pane_tasks, columns_for, max_columns,
    other_terminal_hint, pane_state_text,
};
use super::terminal_cache::{Owner, TerminalCache, terminal_key};
use super::terminal_find::open_find;
use super::terminal_pane::TerminalPane;
use crate::app::dashboard::{Dashboard, TerminalReader};
use crate::app::dashboard_data::{Changed, Part, Seen};
use crate::components::agent_badge::narrow_pane;
use crate::components::button_style::{action_button, button_icon};
use crate::components::chips::CountBadge;
use crate::components::empty_state::EmptyState;
use crate::components::menu::{MenuLayer, icon_entry};
use crate::sidebar::shell_rows::terminal_state;
use crate::tasks::state_filter::width_probe;
use crate::tasks::task_changes::task_of;
use crate::workspaces::wrap_up_rules::is_finished_state;

type OnClick = Rc<dyn Fn(&mut Window, &mut App)>;

/// The tasks "Add a pane" offers: a workspace, not finished, not shown yet.
pub fn pane_candidates<'a, T: Borrow<Task>>(tasks: &'a [T], shown: &[String]) -> Vec<&'a Task> {
    tasks
        .iter()
        .map(task_of)
        .filter(|task| task.workspace.is_some() && !is_finished_state(task.state))
        .filter(|task| !shown.contains(&task.id))
        .collect()
}

/// The user's list after a pane is added or closed. The first change starts from the default
/// list, which the grid showed.
pub fn with_pane(shown: &[String], id: &str, add: bool) -> Vec<String> {
    let mut ids: Vec<String> = shown.iter().filter(|each| *each != id).cloned().collect();
    if add && ids.len() < MAX_PANES {
        ids.push(id.to_owned());
    }
    ids
}

fn layout_label(layout: PaneLayout) -> &'static str {
    match layout {
        PaneLayout::One => "1",
        PaneLayout::Two => "2",
        PaneLayout::Four => "4",
        PaneLayout::Auto => "Auto",
    }
}

fn layout_columns(layout: PaneLayout) -> Option<usize> {
    match layout {
        PaneLayout::One => Some(1),
        PaneLayout::Two => Some(2),
        PaneLayout::Four => Some(4),
        PaneLayout::Auto => None,
    }
}

pub struct AgentPanes {
    dashboard: Entity<Dashboard>,
    maximized: Option<String>,
    width: Entity<Option<f32>>,
    /// The panes are narrower than the agent badge's name needs.
    narrow: bool,
    /// What the grid drew last; the dashboard follow draws again only when it changes.
    facts: GridFacts,
    _subscriptions: [Subscription; 2],
}

impl AgentPanes {
    pub fn new(dashboard: Entity<Dashboard>, cx: &mut Context<Self>) -> Self {
        let width = cx.new(|_| None);
        let observe = cx.observe(&width, |_, _, cx| cx.notify());
        // The grid's tasks, their terminals and the agents' lines come from the dashboard. Root
        // does not draw for those, so the grid asks for its own draw, only for the tasks it shows.
        let mut seen = Seen::default();
        let follow = Dashboard::observe(&dashboard, cx, move |panes, dashboard, cx| {
            let draw = {
                let dashboard = dashboard.read(cx);
                let changed = seen.take(&dashboard.data.gens);
                panes.follow(dashboard, &changed)
            };
            if draw {
                cx.notify();
            }
        });
        AgentPanes {
            dashboard,
            maximized: None,
            width,
            narrow: false,
            facts: GridFacts::default(),
            _subscriptions: [observe, follow],
        }
    }

    /// Reads the grid's facts after a dashboard change; true when the grid must draw again. The
    /// shown tasks are picked again only when the task list or the view changed.
    fn follow(&mut self, dashboard: &Dashboard, changed: &Changed) -> bool {
        let view = changed.any(&[Part::View]);
        let list = view || changed.any_exact(&[Part::Tasks]);
        if !list && !changed.any_exact(&[Part::Terminals, Part::Activity]) {
            return false;
        }
        let data = &dashboard.data;
        if !list {
            return self.facts.set_lists(&data.terminals, &data.activity);
        }
        let shown = agent_pane_tasks(dashboard.view().agent_panes.as_deref(), &data.tasks);
        let ids: Vec<String> = shown.iter().map(|task| task.id.clone()).collect();
        let can_add = !pane_candidates(&data.tasks, &ids).is_empty();
        let tasks = self.facts.set_tasks(&shown);
        let lists = self.facts.set_lists(&data.terminals, &data.activity);
        let added = std::mem::replace(&mut self.facts.can_add, can_add) != can_add;
        view || tasks || lists || added
    }

    fn shown_ids(&self, cx: &App) -> Vec<String> {
        let dashboard = self.dashboard.read(cx);
        agent_pane_tasks(
            dashboard.view().agent_panes.as_deref(),
            &dashboard.data.tasks,
        )
        .into_iter()
        .map(|task| task.id.clone())
        .collect()
    }

    fn change(&mut self, id: &str, add: bool, cx: &mut Context<Self>) {
        let ids = with_pane(&self.shown_ids(cx), id, add);
        if self.maximized.as_deref() == Some(id) {
            self.maximized = None;
        }
        self.dashboard
            .update(cx, |dashboard, cx| dashboard.set_agent_panes(Some(ids), cx));
    }

    fn add_menu(&self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.shown_ids(cx);
        let candidates: Vec<(String, String)> =
            pane_candidates(&self.dashboard.read(cx).data.tasks, &shown)
                .into_iter()
                .map(|task| (task.id.clone(), task.title.clone()))
                .collect();
        let this = cx.weak_entity();
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            for (id, title) in &candidates {
                let (this, id) = (this.clone(), id.clone());
                let entry = icon_entry(format!("{title}  {}", id), "terminal");
                menu = menu.item(entry.handler(move |_, cx| {
                    this.update(cx, |panes, cx| panes.change(&id, true, cx))
                        .ok();
                }));
            }
            menu
        });
        MenuLayer::open(menu, position, window, cx);
    }

    fn header(
        &self,
        count: usize,
        can_add: bool,
        width: Option<f32>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let colors = cx.theme().colors();
        let layout = self.dashboard.read(cx).view().pane_layout;
        let fits = max_columns(width);
        let add = can_add.then(|| {
            action_button("agents-add-pane", "Add a pane")
                .start_icon(button_icon("plus"))
                .label_size(LabelSize::Small)
                .on_click(cx.listener(|panes, event: &ClickEvent, window, cx| {
                    panes.add_menu(event.position(), window, cx)
                }))
        });
        let columns = h_flex().gap_0p5().children(PANE_LAYOUTS.iter().map(|each| {
            let each = *each;
            let too_wide = layout_columns(each).is_some_and(|columns| columns > fits);
            let button = ButtonLike::new(SharedString::from(format!(
                "agents-columns-{}",
                each.as_str()
            )))
            .style(ButtonStyle::Subtle)
            .toggle_state(each == layout)
            .disabled(too_wide)
            .on_click(cx.listener(move |panes, _: &ClickEvent, _, cx| {
                panes
                    .dashboard
                    .update(cx, |dashboard, cx| dashboard.set_pane_layout(each, cx))
            }))
            .child(
                div()
                    .px_1()
                    .child(Label::new(layout_label(each)).size(LabelSize::Small)),
            );
            if too_wide {
                button.tooltip(Tooltip::text("Needs a wider window"))
            } else {
                button
            }
        }));
        h_flex()
            .min_h(px(44.))
            .flex_wrap()
            .flex_none()
            .px_4()
            .gap_2()
            .border_b_1()
            .border_color(colors.border)
            .child(
                Label::new("Agents")
                    .size(LabelSize::Large)
                    .weight(FontWeight::SEMIBOLD),
            )
            .child(CountBadge::new(count))
            .child(div().flex_1())
            .children(add)
            .child(columns)
    }

    /// Maximize or restore one task's pane.
    fn toggle_of(
        &self,
        id: &str,
        cx: &Context<Self>,
    ) -> impl Fn(&mut Window, &mut App) + Clone + 'static {
        let (this, id) = (cx.weak_entity(), id.to_owned());
        move |_: &mut Window, cx: &mut App| {
            this.update(cx, |panes, cx| {
                panes.maximized = if panes.maximized.as_deref() == Some(id.as_str()) {
                    None
                } else {
                    Some(id.clone())
                };
                cx.notify();
            })
            .ok();
        }
    }

    /// The header of a task's pane: its Terminal 1 lane, else the task, always with the mark.
    fn header_of(&self, task: &Task, list: &TerminalList, cx: &Context<Self>) -> PaneHeader {
        let activity = self
            .dashboard
            .read(cx)
            .data
            .activity
            .get(&task.id)
            .and_then(|lines| lines.get("1"))
            .map(|line| line.text.as_str());
        let lanes = agent_lanes(list);
        let lane = lanes.get("1");
        let state = lane
            .and_then(|lane| terminal_state(task, lane))
            .unwrap_or(task.state);
        let agent = lane
            .and_then(|lane| lane.agent.clone().flatten())
            .or_else(|| task.agent.clone());
        let id = task.id.clone();
        let open: OnClick = Rc::new({
            let (dashboard, id) = (self.dashboard.clone(), id.clone());
            move |_: &mut Window, cx: &mut App| {
                dashboard.update(cx, |dashboard, cx| dashboard.open(&id, cx))
            }
        });
        let maximized = self.maximized.as_deref() == Some(id.as_str());
        let this = cx.weak_entity();
        let title = PaneTitle::Task {
            id: id.clone(),
            title: task.title.clone(),
            open: open.clone(),
        };
        let text = pane_state_text(state, activity);
        PaneHeader::new(terminal_key(&id, "1"), title)
            .narrow(self.narrow)
            .agent_shell(Some(state), agent)
            .state_text(Some((text, state == TaskState::NeedsInput)))
            .hint(other_terminal_hint(task, &lanes))
            .maximize(maximized, self.toggle_of(&id, cx))
            .open_workspace(move |window, cx| open(window, cx))
            .close(
                "Remove from Agents (the agent keeps running)",
                move |_, cx| {
                    this.update(cx, |panes, cx| panes.change(&id, false, cx))
                        .ok();
                },
            )
    }

    /// The pane of one task. Its task and list are read where the dashboard holds them.
    fn pane(&self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (header, restoring, source) = {
            let dashboard = self.dashboard.read(cx);
            let task = dashboard.data.task(id)?;
            let none = TerminalList::default();
            let list = dashboard.data.terminals.get(id).unwrap_or(&none);
            let header = self.header_of(task, list, cx);
            (
                header,
                restoring_label(list, "1"),
                dashboard.source()?.clone(),
            )
        };
        let key = terminal_key(id, "1");
        let terminal = TerminalCache::terminal(&source, id, "1", window, cx);
        connect_files(&terminal, &self.dashboard, cx);
        let focused = terminal
            .read(cx)
            .view
            .focus_handle(cx)
            .contains_focused(window, cx);
        let find = TerminalCache::find(&key, cx);
        let this = cx.weak_entity();
        Some(
            TerminalPane::new(key.clone(), terminal.clone(), header)
                .focused(focused)
                .restoring(restoring)
                .find(find, move |window, cx| {
                    this.update(cx, |_, cx| {
                        open_find(key.clone(), terminal.clone(), window, cx)
                    })
                    .ok();
                })
                .on_maximize(self.toggle_of(id, cx))
                .into_any_element(),
        )
    }
}

/// The panes to draw. A maximised pane that left the shown ids (its task ended or was closed
/// elsewhere) is let go, or the grid would stay empty with no way back.
fn visible_ids<'a>(ids: &'a [String], maximized: &mut Option<String>) -> Vec<&'a String> {
    if maximized.as_ref().is_some_and(|id| !ids.contains(id)) {
        *maximized = None;
    }
    match maximized {
        Some(id) => ids.iter().filter(|each| *each == id).collect(),
        None => ids.iter().collect(),
    }
}

impl Render for AgentPanes {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (ids, candidates, layout) = {
            let dashboard = self.dashboard.read(cx);
            let ids = self.shown_ids(cx);
            let candidates = pane_candidates(&dashboard.data.tasks, &ids).len();
            dashboard.show_terminals(TerminalReader::Agents, ids.clone());
            (ids, candidates, dashboard.view().pane_layout)
        };
        let width = *self.width.read(cx);
        let can_add = candidates > 0 && ids.len() < MAX_PANES;
        let header = self.header(ids.len(), can_add, width, cx);
        let visible = visible_ids(&ids, &mut self.maximized);
        let keys: BTreeSet<String> = visible.iter().map(|id| terminal_key(id, "1")).collect();
        TerminalCache::claim(Owner::Agents, keys, cx);
        let body: AnyElement = if visible.is_empty() {
            let mut empty = EmptyState::new("agents-empty", "layout-grid", "No agent is working")
                .body("Start an agent on a task, or add a pane.");
            if can_add {
                empty = empty.action(
                    action_button("agents-empty-add", "Add a pane")
                        .start_icon(button_icon("plus"))
                        .on_click(cx.listener(|panes, event: &ClickEvent, window, cx| {
                            panes.add_menu(event.position(), window, cx)
                        })),
                );
            }
            // A column, as in `no_workspace.rs`: in a row the state sat at the right.
            v_flex()
                .size_full()
                .justify_center()
                .child(empty)
                .into_any_element()
        } else {
            let columns = if self.maximized.is_some() {
                1
            } else {
                columns_for(layout, visible.len(), width)
            };
            self.narrow = narrow_pane(width, columns);
            let panes: Vec<AnyElement> = visible
                .iter()
                .filter_map(|id| self.pane(id, window, cx))
                .collect();
            v_flex()
                .id("agent-panes")
                .size_full()
                .p_2()
                .gap_2()
                .overflow_y_scroll()
                .children(grid_rows(panes, columns))
                .into_any_element()
        };
        v_flex()
            .relative()
            .size_full()
            .child(width_probe(&self.width))
            .child(header)
            .child(div().flex_1().min_h_0().child(body))
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::app::test_views;

    #[gpui::test]
    fn the_empty_state_is_in_the_middle(cx: &mut TestAppContext) {
        let (_, dashboard, cx) = test_views::init_app(cx, |dashboard, _, cx| {
            cx.new(|cx| AgentPanes::new(dashboard, cx))
        });
        dashboard.update(cx, |dashboard, cx| {
            dashboard.set_agent_panes(Some(vec![]), cx);
        });
        cx.run_until_parked();
        let state = cx.debug_bounds("empty-state").expect("no empty state");
        let width = cx.update(|window, _| window.viewport_size().width);
        let off = f32::from(state.center().x) - f32::from(width) / 2.;
        assert!(off.abs() < 1., "{off} px from the middle");
    }

    fn task(id: &str, state: TaskState, workspace: bool) -> Task {
        Task {
            id: id.into(),
            state,
            workspace: workspace.then(|| "/w".into()),
            ..Task::default()
        }
    }

    #[test]
    fn offers_the_open_workspaces_that_are_not_shown() {
        let tasks = [
            task("T-1", TaskState::Running, true),
            task("T-2", TaskState::Review, true),
            task("T-3", TaskState::Done, true),
            task("T-4", TaskState::Ready, false),
        ];
        let offered: Vec<&str> = pane_candidates(&tasks, &["T-1".into()])
            .iter()
            .map(|task| task.id.as_str())
            .collect();
        assert_eq!(offered, ["T-2"]);
    }

    #[test]
    fn a_maximised_pane_that_left_the_grid_is_let_go() {
        let ids: Vec<String> = ["T-2", "T-3"].map(String::from).to_vec();
        let mut maximized = Some("T-1".to_string());
        assert_eq!(visible_ids(&ids, &mut maximized), ["T-2", "T-3"]);
        assert_eq!(maximized, None);
        let mut maximized = Some("T-3".to_string());
        assert_eq!(visible_ids(&ids, &mut maximized), ["T-3"]);
        assert_eq!(maximized.as_deref(), Some("T-3"));
    }

    #[test]
    fn adds_a_pane_at_the_end_and_closes_one_in_place() {
        let shown: Vec<String> = ["T-1", "T-2"].map(String::from).to_vec();
        assert_eq!(with_pane(&shown, "T-3", true), ["T-1", "T-2", "T-3"]);
        assert_eq!(with_pane(&shown, "T-1", false), ["T-2"]);
        let full: Vec<String> = (1..=6).map(|n| format!("T-{n}")).collect();
        assert_eq!(with_pane(&full, "T-7", true).len(), MAX_PANES);
    }
}
