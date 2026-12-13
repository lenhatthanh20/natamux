//! The status bar of docs/ui-spec.md 4.28 (`features/app/StatusBar.tsx`), lean as Zed's: at the
//! left the sidebar and agents toggles. At the right: the app update (T-0214), need you and
//! running as an icon and a count,
//! the background jobs with their menu, the plan limits with theirs, the link dot (its word only while down), then the details
//! toggle, as Zed puts the right dock's toggle at the right. The account is in the title bar and the
//! notify switch in its menu. Under 1024 jobs lose their label (`status_layout`).

use std::rc::Rc;

use gpui::{ClickEvent, FontWeight};
use natamux_proto::tasks::job::Job;
use ui::{ButtonLike, ContextMenu, Tooltip, prelude::*};

use super::jobs::{index_job, index_tip, job_rows, jobs_label, percent};
use super::shell_rules::{LiveItem, needs_you_text, running_text};
use super::status_items::{OnClick, count_item, index_bar, item_label, toggle_item};
use super::status_layout::forced_by_width;
use super::status_limits::{LimitsItem, limits_item};
use super::title_bar::title_bar_height;
use super::update_state::{ItemKind, StatusWords};
use crate::components::colors::signal;
use crate::components::icons::icon_path;
use crate::components::menu::{MenuLayer, row_icon, row_icon_gap};
use crate::components::spinner::Spinner;

type OnOpenTask = Rc<dyn Fn(&str, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct StatusBar {
    live: LiveItem,
    running: usize,
    needs_you: usize,
    /// The daemon's background jobs, oldest first.
    jobs: Vec<Job>,
    /// The plan limits, when an agent told them.
    limits: Option<LimitsItem>,
    /// What the updater does now; None while it has nothing to say.
    update: Option<StatusWords>,
    on_update: OnClick,
    /// Strict mode's tooltip and whether it warns; None in Personal mode.
    strict: Option<(String, bool)>,
    on_strict: OnClick,
    width: f32,
    on_running: OnClick,
    on_needs_you: OnClick,
    on_open_task: OnOpenTask,
    on_toggle_sidebar: OnClick,
    on_toggle_details: OnClick,
    on_toggle_agents: OnClick,
    sidebar: bool,
    /// Whether the details show, or why the toggle cannot show them (`details_toggle`).
    details: Result<bool, &'static str>,
    agents: bool,
}

impl StatusBar {
    pub fn new(
        live: LiveItem,
        running: usize,
        needs_you: usize,
        jobs: Vec<Job>,
        width: f32,
    ) -> Self {
        Self {
            live,
            running,
            needs_you,
            jobs,
            limits: None,
            update: None,
            on_update: Rc::new(|_, _, _| {}),
            strict: None,
            on_strict: Rc::new(|_, _, _| {}),
            width,
            on_running: Rc::new(|_, _, _| {}),
            on_needs_you: Rc::new(|_, _, _| {}),
            on_open_task: Rc::new(|_, _, _| {}),
            on_toggle_sidebar: Rc::new(|_, _, _| {}),
            on_toggle_details: Rc::new(|_, _, _| {}),
            on_toggle_agents: Rc::new(|_, _, _| {}),
            sidebar: false,
            details: Ok(false),
            agents: false,
        }
    }

    /// The states of the three toggles: sidebar and agents at the left, details at the right.
    pub fn toggles(
        mut self,
        sidebar: bool,
        details: Result<bool, &'static str>,
        agents: bool,
    ) -> Self {
        self.sidebar = sidebar;
        self.details = details;
        self.agents = agents;
        self
    }

    /// The "Strict" lock item: its tooltip (`strict_tip`), whether it warns, and its click.
    pub fn strict(
        mut self,
        tip: Option<String>,
        warns: bool,
        f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.strict = tip.map(|tip| (tip, warns));
        self.on_strict = Rc::new(f);
        self
    }

    pub fn limits(mut self, limits: Option<LimitsItem>) -> Self {
        self.limits = limits;
        self
    }

    /// The update item and what its click does (`ItemKind`).
    pub fn update(
        mut self,
        update: Option<StatusWords>,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.update = update;
        self.on_update = Rc::new(on_click);
        self
    }

    pub fn on_running(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_running = Rc::new(f);
        self
    }

    pub fn on_needs_you(
        mut self,
        f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_needs_you = Rc::new(f);
        self
    }

    /// A row of the jobs menu opens its task.
    pub fn on_open_task(mut self, f: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_open_task = Rc::new(f);
        self
    }

    /// The clicks of the sidebar, details and agents toggles.
    pub fn on_toggles(
        mut self,
        sidebar: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        details: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        agents: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_toggle_sidebar = Rc::new(sidebar);
        self.on_toggle_details = Rc::new(details);
        self.on_toggle_agents = Rc::new(agents);
        self
    }
}

pub use crate::app::clock::now_ms;

/// The jobs menu, opened upward from the bar: one row per job with its task and how long it has
/// run. A row without a task is not a link.
fn open_jobs_menu(
    jobs: &[Job],
    on_open_task: OnOpenTask,
    event: &ClickEvent,
    window: &mut Window,
    cx: &mut App,
) {
    let rows = job_rows(jobs, now_ms());
    let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
        for row in rows {
            let text = (row.label.clone(), row.hint.clone());
            let bar = row.percent;
            let render = move |_: &mut Window, cx: &mut App| {
                h_flex()
                    .w_full()
                    .gap(row_icon_gap())
                    .child(row_icon("clock"))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Label::new(text.0.clone()).size(ContextMenu::label_size())),
                    )
                    .children(bar.map(|percent| index_bar(percent, 64.0, 4.0, cx)))
                    .child(item_label(text.1.clone(), Color::Muted))
                    .into_any_element()
            };
            menu = match row.open_task {
                Some(task_id) => {
                    let open = on_open_task.clone();
                    menu.custom_entry(render, move |window, cx| open(&task_id, window, cx))
                }
                None => menu.custom_row(render),
            };
        }
        menu
    });
    MenuLayer::open(menu, event.position(), window, cx);
}

/// "N jobs" for two or more; one job keeps its own label.
fn short_jobs_label(jobs: &[Job]) -> Option<String> {
    match jobs {
        [] | [_] => jobs_label(jobs),
        many => Some(format!("{} jobs", many.len())),
    }
}

fn on(shown: bool, hide: &'static str, show: &'static str) -> &'static str {
    if shown { hide } else { show }
}

/// The two toggles at the left: sidebar, agents.
fn left_toggles(
    sidebar: bool,
    agents: bool,
    on_sidebar: OnClick,
    on_agents: OnClick,
) -> impl IntoElement {
    h_flex()
        .gap(rems_from_px(2.0_f32))
        .child(toggle_item(
            "toggle-sidebar",
            "panel-left",
            on(sidebar, "Hide sidebar", "Show sidebar"),
            "sidebar.toggle",
            sidebar,
            None,
            on_sidebar,
        ))
        .child(toggle_item(
            "toggle-agents",
            "layout-grid",
            on(agents, "Hide agents", "Show agents"),
            "agents.toggle",
            agents,
            None,
            on_agents,
        ))
}

/// The details toggle, last at the right: it opens the right dock.
fn details_toggle(details: Result<bool, &'static str>, on_click: OnClick) -> impl IntoElement {
    let shown = details == Ok(true);
    toggle_item(
        "toggle-details",
        "panel-right",
        on(shown, "Hide details", "Show details"),
        "details.toggle",
        shown,
        details.err(),
        on_click,
    )
}

/// The connection: a dot in the link's colour, and its word only while the link is down.
fn live_item(live: LiveItem, cx: &App) -> impl IntoElement {
    let dot = if live.ok {
        cx.theme().status().success
    } else {
        signal(cx).fg
    };
    let tip: SharedString = live.tooltip().into();
    let label = live.shown_label();
    h_flex()
        .id("status-live")
        .h(rems_from_px(24.0_f32))
        .px(rems_from_px(6.0_f32))
        .gap(rems_from_px(6.0_f32))
        .rounded(rems_from_px(6.0_f32))
        .tooltip(Tooltip::text(tip))
        .child(
            div()
                .flex_none()
                .size(rems_from_px(6.0_f32))
                .rounded_full()
                .bg(dot),
        )
        .when_some(label, |this, label| {
            this.child(item_label(label, Color::Muted))
        })
}

/// The update: a spinner while it checks or downloads, then what a click does.
fn update_item(words: StatusWords, on_click: OnClick, icon_only: bool) -> ButtonLike {
    let (icon, color) = match words.kind {
        ItemKind::Busy => (None, Color::Muted),
        ItemKind::Restart => (Some("arrow-up"), Color::Accent),
        ItemKind::OpenPage => (Some("download"), Color::Muted),
        ItemKind::Retry => (Some("circle-alert"), Color::Error),
    };
    let glyph = match icon {
        Some(name) => Icon::from_path(icon_path(name))
            .size(IconSize::Small)
            .color(color)
            .into_any_element(),
        None => Spinner::new(IconSize::Small).into_any_element(),
    };
    ButtonLike::new("status-update")
        .height(rems_from_px(24.0_f32).into())
        .when_some(words.tooltip, |this, tip| this.tooltip(Tooltip::text(tip)))
        .when(words.kind != ItemKind::Busy, |this| {
            this.on_click(move |event, window, cx| on_click(event, window, cx))
        })
        .child(
            h_flex()
                .gap(rems_from_px(6.0_f32))
                .child(glyph)
                .when(!icon_only, |this| {
                    this.child(item_label(words.label, color))
                }),
        )
}

/// The background jobs with their menu; none while no job runs. An index job shows its bar in
/// place of the spinner (T-0434): the label drops first on a narrow bar, the bar stays.
fn jobs_item(jobs: Vec<Job>, open: OnOpenTask, icon_only: bool, cx: &App) -> Option<ButtonLike> {
    let label = short_jobs_label(&jobs)?;
    let index = index_job(&jobs).map(|(job, progress)| {
        (
            percent(progress.done, progress.total),
            index_tip(job, progress),
        )
    });
    let tip = match &index {
        Some((_, tip)) if jobs.len() == 1 => tip.clone(),
        _ => "Show background jobs".to_owned(),
    };
    let glyph = match &index {
        Some((percent, _)) => index_bar(*percent, 48.0, 4.0, cx).into_any_element(),
        None => Spinner::new(IconSize::Small).into_any_element(),
    };
    Some(
        ButtonLike::new("status-jobs")
            .height(rems_from_px(24.0_f32).into())
            .tooltip(Tooltip::text(tip))
            .on_click(move |event, window, cx| {
                open_jobs_menu(&jobs, open.clone(), event, window, cx)
            })
            .child(
                h_flex()
                    .gap(rems_from_px(6.0_f32))
                    .child(glyph)
                    .when(!icon_only, |this| {
                        this.child(item_label(label, Color::Muted))
                    }),
            ),
    )
}

impl RenderOnce for StatusBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let condensed = forced_by_width(Some(self.width));
        let signal_fg = Color::Custom(signal(cx).fg);
        let needs = (self.needs_you > 0).then(|| {
            let count = Label::new(self.needs_you.to_string())
                .size(LabelSize::Small)
                .weight(FontWeight::MEDIUM)
                .color(signal_fg);
            let tip = needs_you_text(self.needs_you);
            count_item("status-needs-you", "circle-alert", signal_fg, count, tip)
                .on_click(move |event, window, cx| (self.on_needs_you)(event, window, cx))
        });
        let running = (self.running > 0).then(|| {
            let count = item_label(self.running.to_string(), Color::Muted);
            let tip = running_text(self.running);
            count_item("status-running", "circle-play", Color::Muted, count, tip)
                .on_click(move |event, window, cx| (self.on_running)(event, window, cx))
        });
        let strict = self.strict.map(|(tip, warns)| {
            let color = if warns { Color::Warning } else { Color::Muted };
            count_item(
                "status-strict",
                "shield",
                color,
                item_label("Strict", color),
                tip,
            )
            .on_click(move |event, window, cx| (self.on_strict)(event, window, cx))
        });
        let update_icon_only = condensed.icon_only.contains(&"update");
        let update = self
            .update
            .map(|words| update_item(words, self.on_update, update_icon_only));
        h_flex()
            .flex_none()
            .w_full()
            .h(title_bar_height(window))
            .px(rems_from_px(6.0_f32))
            .gap(rems_from_px(2.0_f32))
            .overflow_hidden()
            .bg(colors.status_bar_background)
            .border_t_1()
            .border_color(colors.border_variant)
            .child(left_toggles(
                self.sidebar,
                self.agents,
                self.on_toggle_sidebar,
                self.on_toggle_agents,
            ))
            .child(div().flex_1())
            .children(strict)
            .children(update)
            .children(needs)
            .children(running)
            .children(jobs_item(
                self.jobs,
                self.on_open_task,
                condensed.icon_only.contains(&"jobs"),
                cx,
            ))
            .children(
                self.limits
                    .map(|item| limits_item(item, condensed.icon_only.contains(&"limits"), cx)),
            )
            .child(live_item(self.live, cx))
            .child(details_toggle(self.details, self.on_toggle_details))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(label: &str) -> Job {
        serde_json::from_value(serde_json::json!({
            "id": label, "kind": "push", "label": label, "taskId": null, "startedAt": "2026-10-21T09:00:00.000Z"
        }))
        .expect("a job")
    }

    #[test]
    fn says_n_jobs_for_two_or_more() {
        assert_eq!(short_jobs_label(&[]), None);
        assert_eq!(
            short_jobs_label(&[job("a"), job("b")]).as_deref(),
            Some("2 jobs")
        );
    }
}
