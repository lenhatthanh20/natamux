//! The label filter of the All tasks header (T-0466): a Label button that opens a menu of the
//! labels in the list, each as its label tag with its count and a check mark when picked (OR between
//! them), then "No label" and "Clear filter". An active filter shows as a chip whose × clears
//! it. Modelled on `state_filter.rs`.

use gpui::{ClickEvent, Entity, FontWeight, Point};
use natamux_proto::tasks::task::Task;
use ui::{ContextMenu, Tooltip, prelude::*};

use super::label_filter_rules::{LabelFilter, chip_text, menu_labels, no_label_count};
use super::task_attention::filter_task_refs;
use super::task_changes::task_of;
use crate::app::dashboard::Dashboard;
use crate::app::dashboard_data::Part;
use crate::components::chips::label_tag;
use crate::components::icons::icon_path;
use crate::components::menu::{MenuLayer, icon_entry};

/// The button's and the chip's text size, height, side padding, gap and radius, in px.
const TEXT: f32 = 12.0;
const HEIGHT: f32 = 24.0;
const PAD: f32 = 9.0;
const GAP: f32 = 6.0;
const RADIUS: f32 = 6.0;
/// The menu row's gap and count size, in px.
const ROW_GAP: f32 = 8.0;
const COUNT_TEXT: f32 = 11.0;

/// What the menu offers: from `menu_labels` and `no_label_count`, over the tasks the state filter
/// and the search keep, so each count is the rows that label shows.
#[derive(Clone)]
pub struct LabelMenu {
    pub labels: Vec<(String, usize)>,
    pub no_label: usize,
    pub active: LabelFilter,
}

// How often a menu was built on this thread: a header draw must not build one.
#[cfg(test)]
thread_local! {
    pub static MENUS_BUILT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl LabelMenu {
    pub fn of(dashboard: &Dashboard) -> Self {
        #[cfg(test)]
        MENUS_BUILT.with(|built| built.set(built.get() + 1));
        let active = dashboard.label_filter.clone();
        let (state, search) = (dashboard.state_filter, &dashboard.filter);
        let tasks = &dashboard.data.tasks;
        let kept = filter_task_refs(tasks, state, search, &LabelFilter::default());
        let kept: Vec<&Task> = kept.into_iter().map(task_of).collect();
        LabelMenu {
            labels: menu_labels(&kept, &active),
            no_label: no_label_count(&kept),
            active,
        }
    }
}

#[derive(IntoElement)]
pub struct LabelFilterButton {
    dashboard: Entity<Dashboard>,
}

impl LabelFilterButton {
    pub fn new(dashboard: Entity<Dashboard>) -> Self {
        Self { dashboard }
    }
}

impl Dashboard {
    /// Lives here, as `dashboard.rs` is full. The filter is not saved: it starts empty.
    pub fn set_label_filter(&mut self, filter: LabelFilter, cx: &mut Context<Self>) {
        self.label_filter = filter;
        // As `touch_view`: the views that read the filter draw again.
        self.data.gens.bump(Part::View);
        cx.notify();
    }
}

fn change(dashboard: &Entity<Dashboard>, cx: &mut App, edit: impl FnOnce(&mut LabelFilter)) {
    dashboard.update(cx, |dashboard, cx| {
        let mut filter = dashboard.label_filter.clone();
        edit(&mut filter);
        dashboard.set_label_filter(filter, cx);
    });
}

/// A menu row: the check slot, the label tag (plain muted "No label" for `None`) and the count.
fn menu_row(name: Option<&str>, count: usize, picked: bool, cx: &App) -> AnyElement {
    let check = div()
        .flex_none()
        .w(rems_from_px(12.0_f32))
        .when(picked, |slot| {
            slot.child(Icon::from_path(icon_path("check")).size(IconSize::XSmall))
        });
    h_flex()
        .w_full()
        .gap(rems_from_px(ROW_GAP))
        .child(check)
        // A flex row, so the tag keeps its own width and does not stretch to its max.
        .child(
            h_flex().flex_1().min_w_0().child(match name {
                Some(name) => label_tag(name, false, cx),
                None => Label::new("No label")
                    .size(ContextMenu::label_size())
                    .color(Color::Muted)
                    .into_any_element(),
            }),
        )
        .child(
            Label::new(count.to_string())
                .size(LabelSize::Custom(rems_from_px(COUNT_TEXT)))
                .color(Color::Muted),
        )
        .into_any_element()
}

/// Opens the menu at `position`. Each pick changes the filter at once.
pub fn open_menu(
    dashboard: &Entity<Dashboard>,
    menu: LabelMenu,
    position: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let dashboard = dashboard.clone();
    let built = ContextMenu::build(window, cx, move |mut list, _, _| {
        list = list.header("Filter by label");
        for (name, count) in menu.labels {
            let picked = menu.active.labels.contains(&name);
            let shown = name.clone();
            let draw =
                move |_: &mut Window, cx: &mut App| menu_row(Some(&shown), count, picked, cx);
            let pick = dashboard.clone();
            list = list.custom_entry(draw, move |_, cx| {
                change(&pick, cx, |filter| filter.toggle(&name))
            });
        }
        let (no_label, picked) = (menu.no_label, menu.active.no_label);
        let pick = dashboard.clone();
        list = list.separator().custom_entry(
            move |_, cx| menu_row(None, no_label, picked, cx),
            move |_, cx| change(&pick, cx, LabelFilter::toggle_no_label),
        );
        let reset = icon_entry("Clear filter", "x")
            .disabled(menu.active.is_empty())
            .handler(move |_, cx| clear(&dashboard, cx));
        list.separator().item(reset)
    });
    MenuLayer::open(built, position, window, cx);
}

fn clear(dashboard: &Entity<Dashboard>, cx: &mut App) {
    change(dashboard, cx, |filter| *filter = LabelFilter::default());
}

/// "Label: [bug] [ui] ×": the active filter, one tag per picked label; × clears it. `text` is its
/// tooltip, with every name.
fn active_chip(
    dashboard: &Entity<Dashboard>,
    filter: &LabelFilter,
    text: String,
    cx: &App,
) -> AnyElement {
    let bg = cx.theme().colors().ghost_element_selected;
    let dashboard = dashboard.clone();
    let muted = |text: &'static str| {
        Label::new(text)
            .size(LabelSize::Custom(rems_from_px(TEXT)))
            .color(Color::Muted)
    };
    h_flex()
        .id("label-filter-active")
        .flex_none()
        .h(rems_from_px(HEIGHT))
        .pl(rems_from_px(PAD))
        .pr(rems_from_px(2.0_f32))
        .gap(rems_from_px(GAP))
        .rounded(rems_from_px(RADIUS))
        .bg(bg)
        .tooltip(Tooltip::text(text))
        .child(muted("Label:"))
        .children(filter.labels.iter().map(|name| label_tag(name, false, cx)))
        .when(filter.no_label, |chip| chip.child(muted("no label")))
        .child(
            IconButton::new("label-filter-clear", IconName::Close)
                .icon_size(IconSize::XSmall)
                .tooltip(Tooltip::text("Clear label filter"))
                .on_click(move |_, _, cx| clear(&dashboard, cx)),
        )
        .into_any_element()
}

impl RenderOnce for LabelFilterButton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let hover = cx.theme().colors().ghost_element_hover;
        let filter = &self.dashboard.read(cx).label_filter;
        let chip = chip_text(filter).map(|text| active_chip(&self.dashboard, filter, text, cx));
        let dashboard = self.dashboard;
        let button = h_flex()
            .id("label-filter")
            .flex_none()
            .h(rems_from_px(HEIGHT))
            .px(rems_from_px(PAD))
            .gap(rems_from_px(GAP))
            .rounded(rems_from_px(RADIUS))
            .cursor_pointer()
            .hover(|style| style.bg(hover))
            .child(
                Icon::from_path(icon_path("tag"))
                    .size(IconSize::Small)
                    .color(Color::Muted),
            )
            .child(
                Label::new("Label")
                    .size(LabelSize::Custom(rems_from_px(TEXT)))
                    .weight(FontWeight::MEDIUM)
                    .color(Color::Muted),
            )
            .on_click(move |event: &ClickEvent, window, cx| {
                // Built here, not in the header draw: it counts every task.
                let menu = LabelMenu::of(dashboard.read(cx));
                open_menu(&dashboard, menu, event.position(), window, cx)
            });
        h_flex()
            .flex_none()
            .gap(rems_from_px(GAP))
            .child(button)
            .children(chip)
    }
}
