//! The sidebar (docs/ui-spec.md 3.1, `Sidebar.tsx`): the filter field (`/`), the All tasks row
//! with its count, the "Workspaces" header with Start a task, and the tree, which is the only part
//! that scrolls. The shell (`app/window.rs`) sets its width, its resize handle and the drawer.

// The spec names the view after its folder.
#![allow(clippy::module_inception)]

use gpui::{
    ClickEvent, Entity, FocusHandle, Focusable, FontWeight, Stateful, StyleRefinement, Subscription,
};
use natamux_proto::tasks::task::TaskState;
use ui::{ButtonLike, Tab, Tooltip, prelude::*};

use super::row_menu::open_sort_menu;
use super::workspace_tree::WorkspaceTree;
use crate::agents::agent_choices::agent_label;
use crate::app::commands::shortcut_of;
use crate::app::dashboard::Dashboard;
use crate::app::dashboard_data::{Link, Part, Seen};
use crate::app::shortcuts::Back;
use crate::components::agent_badge::AgentIcon;
use crate::components::button_style::quiet_button;
use crate::components::chips::{Kbd, tip_with_keys};
use crate::components::colors::state_colors;
use crate::components::form::text_editor;
use crate::components::icons::icon_path;
use crate::components::skeleton::{Loading, SkeletonList};
use crate::components::text_size::row_text;
use crate::projects::projects_dialog;
use crate::sidebar::sidebar_text::masked;
use crate::terminals::pane_rules::agent_pane_tasks;
use crate::text_view::text_box::{TextBox, TextEvent};
use crate::workspaces::new_workspace_dialog;

pub struct Sidebar {
    dashboard: Entity<Dashboard>,
    filter: TextBox,
    tree: Entity<WorkspaceTree>,
    /// The dashboard parts the sidebar last followed; the tree follows its own.
    seen: Seen,
    _subscriptions: Vec<Subscription>,
}

impl Sidebar {
    pub fn new(dashboard: Entity<Dashboard>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter = text_editor("Filter tasks", None, window, cx);
        let edits = filter.subscribe(cx, |sidebar, editor, event, cx| {
            if event == TextEvent::Edited {
                let text = editor.text(cx);
                sidebar
                    .dashboard
                    .update(cx, |dashboard, cx| dashboard.set_filter(text, cx));
            }
        });
        // Clear filter in main's empty state changes the dashboard's filter: the field follows.
        let observe =
            Dashboard::observe_in(&dashboard, window, cx, |sidebar, dashboard, window, cx| {
                let parts = [Part::Tasks, Part::Repos, Part::Link, Part::View];
                let gens = dashboard.read(cx).data.gens;
                // Neither the selection nor a panel width shows here.
                if !sidebar.seen.take(&gens).any_exact(&parts) {
                    return;
                }
                let wanted = dashboard.read(cx).filter.clone();
                if sidebar.filter.text(cx) != wanted {
                    sidebar.filter.set_text(wanted, window, cx);
                }
                cx.notify();
            });
        let tree = cx.new(|cx| WorkspaceTree::new(dashboard.clone(), cx));
        Sidebar {
            dashboard,
            filter,
            tree,
            seen: Seen::default(),
            _subscriptions: vec![edits, observe],
        }
    }

    /// The filter field, for `--smoke`.
    pub fn filter(&self) -> TextBox {
        self.filter.clone()
    }

    /// The tree, for `--gate2` and for focus moves of the shell.
    pub fn tree(&self) -> &Entity<WorkspaceTree> {
        &self.tree
    }

    /// Esc in the field clears it, then leaves it for the tree, where the single keys work.
    fn escape(&mut self, _: &Back, window: &mut Window, cx: &mut Context<Self>) {
        if self.filter.text(cx).is_empty() {
            let tree = self.tree.focus_handle(cx);
            window.focus(&tree, cx);
        } else {
            self.filter.clear(window, cx);
        }
    }

    fn filter_field(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        let empty = self.filter.text(cx).is_empty();
        let clear = (!empty).then(|| {
            IconButton::new("filter-clear", IconName::Close)
                .icon_size(IconSize::XSmall)
                .tooltip(Tooltip::text("Clear the filter"))
                .on_click(cx.listener(|sidebar, _: &ClickEvent, window, cx| {
                    sidebar.filter.clear(window, cx);
                }))
        });
        let hint = empty.then(|| Kbd::new(shortcut_of("filter.focus").unwrap_or("/")));
        // A bar as high as Zed's tab bars, so one line runs under the sidebar, main and the dock.
        h_flex()
            .flex_none()
            .h(Tab::container_height(cx))
            .px_3()
            .gap(rems_from_px(6.0_f32))
            .border_b_1()
            .border_color(colors.border_variant)
            .on_action(cx.listener(Self::escape))
            .child(lucide("list-filter").color(Color::Muted))
            .child(div().min_w_0().flex_1().child(self.filter.clone()))
            .children(clear)
            .children(hint)
    }

    fn all_tasks_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let dashboard = self.dashboard.read(cx);
        let count = dashboard.data.tasks.len();
        let active = dashboard.open_task.is_none() && !dashboard.agents_open;
        nav_row("nav-all-tasks", "list-todo", "All tasks", count, active, cx).on_click(cx.listener(
            |sidebar, _: &ClickEvent, _, cx| {
                sidebar
                    .dashboard
                    .update(cx, |dashboard, cx| dashboard.back(cx));
            },
        ))
    }

    /// The Agents grid (4.23): the panes of the tasks whose agents work or wait.
    fn agents_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let dashboard = self.dashboard.read(cx);
        let view = dashboard.view();
        let count = agent_pane_tasks(view.agent_panes.as_deref(), &dashboard.data.tasks).len();
        let active = dashboard.agents_open;
        nav_row("nav-agents", "layout-grid", "Agents", count, active, cx).on_click(cx.listener(
            |sidebar, _: &ClickEvent, _, cx| {
                sidebar
                    .dashboard
                    .update(cx, |dashboard, cx| dashboard.open_agents(cx));
            },
        ))
    }

    fn workspaces_header(&self) -> impl IntoElement {
        let keys = shortcut_of("workspace.new").unwrap_or_default();
        let dashboard = self.dashboard.clone();
        let sorted = self.dashboard.clone();
        let add_to = self.dashboard.clone();
        h_flex()
            .h(rems_from_px(26.0_f32))
            .pl_2()
            .pr(rems_from_px(2.0_f32))
            .child(
                div().flex_1().child(
                    Label::new("WORKSPACES")
                        .size(LabelSize::Custom(rems_from_px(11_f32)))
                        .weight(FontWeight::SEMIBOLD)
                        .color(Color::Muted),
                ),
            )
            .child(
                ButtonLike::new("workspaces-sort")
                    .style(ButtonStyle::Subtle)
                    .child(
                        lucide("arrow-down-up")
                            .size(IconSize::Small)
                            .color(Color::Muted),
                    )
                    .tooltip(Tooltip::text("Sort workspaces"))
                    .on_click(move |event: &ClickEvent, window, cx| {
                        open_sort_menu(&sorted, event.position(), window, cx);
                    }),
            )
            // It opens the dialog directly: an action is lost while no view has the focus.
            .child(
                div()
                    .debug_selector(|| "workspaces-add-project".into())
                    .child(
                        ButtonLike::new("workspaces-add-project")
                            .style(ButtonStyle::Subtle)
                            .child(
                                lucide("folder-plus")
                                    .size(IconSize::Small)
                                    .color(Color::Muted),
                            )
                            .tooltip(Tooltip::text("Add a project"))
                            .on_click(move |_, window, cx| {
                                projects_dialog::open(&add_to, window, cx);
                            }),
                    ),
            )
            .child(
                IconButton::new("workspaces-start", IconName::Plus)
                    .icon_size(IconSize::Small)
                    .tooltip(tip_with_keys("Start a task", keys))
                    .on_click(move |_, window, cx| {
                        new_workspace_dialog::open(&dashboard, None, window, cx);
                    }),
            )
    }
}

impl Focusable for Sidebar {
    /// The drawer gives the focus to the tree.
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.tree.focus_handle(cx)
    }
}

impl Render for Sidebar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let data = &self.dashboard.read(cx).data;
        let loading = !data.loaded && data.link == Link::Loading;
        let no_projects = data.loaded
            && data.repos.is_empty()
            && !data.tasks.iter().any(|task| task.workspace.is_some());
        // Card blocks: 50 px card plus the 8 px gap. The tree draws again only when it notifies
        // itself (its observers and its focus), not each time this view draws.
        let tree = Loading::new("sidebar-loading", loading, SkeletonList::new(4, 58.)).content(
            self.tree
                .clone()
                .cached(StyleRefinement::default().size_full()),
        );
        let none = no_projects.then(|| {
            let add_to = self.dashboard.clone();
            h_flex()
                .gap_2()
                .py_1()
                .pl_2()
                .child(small("No projects yet"))
                .child(
                    div()
                        .debug_selector(|| "sidebar-add-project".into())
                        .child(
                            quiet_button("sidebar-add-project", "Add project")
                                .label_size(LabelSize::Small)
                                .on_click(move |_, window, cx| {
                                    projects_dialog::open(&add_to, window, cx);
                                }),
                        ),
                )
        });
        v_flex().size_full().child(self.filter_field(cx)).child(
            v_flex()
                .min_h_0()
                .flex_1()
                .gap_2()
                .pt_2()
                .child(
                    v_flex()
                        .px_2()
                        .child(self.all_tasks_row(cx))
                        .child(self.agents_row(cx)),
                )
                .child(
                    v_flex()
                        .min_h_0()
                        .flex_1()
                        .child(div().px_2().child(self.workspaces_header()))
                        .child(div().min_h_0().flex_1().child(tree))
                        .children(none),
                ),
        )
    }
}

/// A 26 px nav row of the sidebar: All tasks and Agents, with their counts.
fn nav_row(
    id: &'static str,
    icon: &str,
    label: &'static str,
    count: usize,
    active: bool,
    cx: &App,
) -> Stateful<Div> {
    let colors = cx.theme().colors();
    h_flex()
        .id(id)
        .h(rems_from_px(26.0_f32))
        .px_2()
        .gap(rems_from_px(6.0_f32))
        .rounded_sm()
        .cursor_pointer()
        .hover(|style| style.bg(colors.ghost_element_hover))
        .active(|style| style.bg(colors.ghost_element_active))
        .when(active, |row| row.bg(colors.ghost_element_selected))
        .child(lucide(icon).size(IconSize::Small).color(Color::Muted))
        .child(
            div()
                .flex_1()
                .child(Label::new(label).size(row_text()).color(Color::Muted)),
        )
        .child(small(count.to_string()))
}

// Text and icons the sidebar's rows share.

pub(super) fn private(text: &str, blurred: bool) -> SharedString {
    if blurred {
        masked(text).into()
    } else {
        text.to_owned().into()
    }
}

pub(super) fn small(text: impl Into<SharedString>) -> Label {
    Label::new(text)
        .size(LabelSize::Custom(rems_from_px(12_f32)))
        .color(Color::Muted)
        .single_line()
}

pub(super) fn mono(text: impl Into<SharedString>, cx: &App) -> Label {
    Label::new(text)
        .size(LabelSize::Custom(rems_from_px(11_f32)))
        .color(Color::Muted)
        .buffer_font(cx)
        .single_line()
}

pub(super) fn lucide(name: &str) -> Icon {
    Icon::from_path(icon_path(name)).size(IconSize::XSmall)
}

/// The agent of a task or a terminal, as a small mark with its name in the tooltip.
pub(super) fn agent_mark(id: ElementId, agent: &str) -> impl IntoElement {
    div()
        .id(id)
        .flex_none()
        .child(AgentIcon::new(Some(agent.to_owned())))
        .tooltip(Tooltip::text(agent_label(Some(agent))))
}

/// The 6 px dot of a state, such as the one after the count of a folded group.
pub(super) fn state_dot(state: TaskState, cx: &App) -> impl IntoElement {
    let color = state_colors(state, cx).fg;
    div()
        .flex_none()
        .size(rems_from_px(6.0_f32))
        .rounded_full()
        .bg(color)
}
