//! The view header of All tasks: the title with the count, the state filter, the label filter,
//! Show finished (on Board only) and the layout switch: three icon toggle buttons, in one 32 px
//! toolbar. A child of `task_view.rs`, so it reads the view's fields.

use gpui::FontWeight;
use ui::{Checkbox, Tooltip, prelude::*};

use super::TaskView;
use crate::app::commands::shortcut_of;
use crate::app::view_state::Layout;
use crate::components::chips::{CountBadge, tip_with_keys};
use crate::tasks::label_filter::{LabelFilterButton, LabelMenu};
use crate::tasks::state_filter::{StateFilter, width_probe};
use crate::tasks::task_attention::{count_by_state, filter_task_refs};
use crate::tasks::task_changes::task_of;
use crate::tasks::task_view_rules::{NARROW_BELOW, filter_states};

impl TaskView {
    pub(super) fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let colors = cx.theme().colors();
        let main_width = *self.main_width.read(cx);
        let narrow = main_width.is_some_and(|width| width < NARROW_BELOW);
        let dashboard = self.dashboard.read(cx);
        let layout = dashboard.view().layout;
        let show_finished = dashboard.view().show_finished;
        let (search, labels) = (&dashboard.filter, &dashboard.label_filter);
        // Each count is the rows its chip shows: the other filters apply, its own not.
        let searched = filter_task_refs(&dashboard.data.tasks, None, search, labels);
        let searched = searched.into_iter().map(task_of);
        let states = filter_states(&count_by_state(searched), dashboard.state_filter);
        let label_filter = LabelFilterButton::new(self.dashboard.clone(), LabelMenu::of(dashboard));
        let filter = StateFilter::new(
            self.dashboard.clone(),
            states,
            dashboard.state_filter,
            main_width,
        );
        let count = self.shown_ids.len();
        let toggle = self.dashboard.clone();
        h_flex()
            .relative()
            .flex_none()
            .h(rems_from_px(32.0_f32))
            .px_3()
            .gap_3()
            .border_b_1()
            .border_color(colors.border_variant)
            .child(width_probe(&self.main_width))
            .child(Label::new("All tasks").weight(FontWeight::SEMIBOLD))
            .child(CountBadge::new(count))
            .child(filter)
            .child(label_filter)
            .child(
                h_flex()
                    .ml_auto()
                    .flex_none()
                    .gap_3()
                    .when(layout == Layout::Board, |row| {
                        row.child(
                            Checkbox::new("show-finished", show_finished.into())
                                .label(if narrow { "Finished" } else { "Show finished" })
                                .on_click(move |_, _, cx| {
                                    toggle.update(cx, |dashboard, cx| {
                                        dashboard.toggle_show_finished(cx)
                                    })
                                }),
                        )
                    })
                    .child(self.layout_switch(layout)),
            )
    }

    /// Table, Board and Progress as three icon toggle buttons.
    fn layout_switch(&self, layout: Layout) -> impl IntoElement + use<> {
        let layouts = [
            (Layout::Table, "Table", IconName::Table, "view.table"),
            (Layout::Board, "Board", IconName::DiffSplit, "view.board"),
            // lucide `list-checks` cannot go in an IconButton, which takes an IconName.
            (
                Layout::Progress,
                "Progress",
                IconName::ListTodo,
                "view.progress",
            ),
        ];
        h_flex()
            .gap_0p5()
            .children(layouts.map(|(to, name, icon, command)| {
                let pick = self.dashboard.clone();
                let mut button = IconButton::new(("task-layout", to as usize), icon)
                    .icon_size(IconSize::Small)
                    .toggle_state(layout == to)
                    .on_click(move |_, _, cx| {
                        pick.update(cx, |dashboard, cx| dashboard.set_layout(to, cx));
                    });
                button = match shortcut_of(command) {
                    Some(keys) => button.tooltip(tip_with_keys(name, keys)),
                    None => button.tooltip(Tooltip::text(name)),
                };
                button
            }))
    }
}
