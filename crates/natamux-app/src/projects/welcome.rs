//! The welcome of the All tasks main area when there are no tasks (docs/ui-spec.md 4.19): a
//! centred header, three steps in one card (a project, the agent sign-ins, the workflow), then
//! Add task and Start a task. The texts and choices are `welcome_rules.rs`.

use std::rc::Rc;

use gpui::{ClickEvent, FontWeight, img};
use natamux_proto::projects::repo::Repo;
use ui::{Tooltip, prelude::*};

use super::welcome_rules::{
    AGENTS_DOCS_LINK, AGENTS_DOCS_URL, NO_PROJECT_TIP, SIGN_IN_BODY, SUBTITLE, WELCOME_AGENTS,
    project_line, settings_target,
};
use crate::agents::agent_choices::agent_label;
use crate::app::links::open_link;
use crate::components::agent_badge::AgentIcon;
use crate::components::button_style::{action_button, button_icon, quiet_button};
use crate::components::icons::icon_path;
use crate::components::settings_card::{SeparatorInset, SettingsCard};

type OnClick = Rc<dyn Fn(&mut Window, &mut App)>;
type OnPick = Rc<dyn Fn(String, &mut Window, &mut App)>;

/// Under this width the step text no longer shares its line with the action, so the action
/// wraps under it.
const STEP_TEXT_MIN: f32 = 280.;

#[derive(IntoElement)]
pub struct Welcome {
    pub repos: Vec<Repo>,
    /// A folder is being added: "Choose folder…" waits.
    pub adding: bool,
    pub on_choose: OnClick,
    pub on_type_path: OnClick,
    /// Gets the id of the project whose settings open.
    pub on_settings: OnPick,
    /// The row under the card: Add task and Start a task.
    pub actions: AnyElement,
}

/// One step: the number (or the check when done), the title, its body and the action at the
/// right. The text and the action share a wrapping row, so a narrow card puts the action under
/// the text, lined up with it.
fn step(
    number: u32,
    done: bool,
    title: &'static str,
    body: impl IntoElement,
    action: Option<AnyElement>,
    cx: &App,
) -> impl IntoElement {
    let mark = if done {
        Icon::from_path(icon_path("check"))
            .size(IconSize::Small)
            .color(Color::Success)
            .into_any_element()
    } else {
        Label::new(number.to_string())
            .size(LabelSize::Small)
            .color(Color::Muted)
            .into_any_element()
    };
    let gap = rems_from_px(12.0_f32);
    h_flex()
        .w_full()
        .items_start()
        .p(gap)
        .gap(gap)
        .child(
            div()
                .flex_none()
                .size(px(24.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(cx.theme().colors().element_background)
                .child(mark),
        )
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .flex_wrap()
                .items_start()
                .gap(gap)
                .child(
                    v_flex()
                        .flex_grow_1()
                        .flex_basis(px(STEP_TEXT_MIN))
                        .min_w_0()
                        .gap_0p5()
                        .child(Label::new(title).weight(FontWeight::MEDIUM))
                        .child(body),
                )
                .children(action.map(|action| h_flex().flex_none().gap_1p5().child(action))),
        )
}

/// A supported agent: its logo and name in a pill. Not a button.
fn agent_chip(id: &'static str, cx: &App) -> impl IntoElement {
    let colors = cx.theme().colors();
    h_flex()
        .flex_none()
        .h(px(24.))
        .pl(px(7.))
        .pr(px(9.))
        .gap_1p5()
        .rounded_full()
        .border_1()
        .border_color(colors.border_variant)
        .bg(colors.editor_background)
        .child(AgentIcon::new(Some(id.to_owned())).size(16.))
        .child(
            Label::new(agent_label(Some(id)))
                .size(LabelSize::Small)
                .single_line(),
        )
}

/// Step 2's body: the sentence, the agent chips and the docs link.
fn sign_in_body(cx: &App) -> impl IntoElement {
    let link = h_flex()
        .id("welcome-agents-docs")
        .mt_1p5()
        .gap_1()
        .cursor_pointer()
        .child(
            Label::new(AGENTS_DOCS_LINK)
                .size(LabelSize::Small)
                .color(Color::Accent),
        )
        .child(
            Icon::new(IconName::ArrowUpRight)
                .size(IconSize::XSmall)
                .color(Color::Accent),
        )
        .on_click(|_: &ClickEvent, _, cx| open_link(AGENTS_DOCS_URL, cx));
    v_flex()
        .items_start()
        .child(Label::new(SIGN_IN_BODY).color(Color::Muted))
        .child(
            h_flex()
                .w_full()
                .mt_1p5()
                .flex_wrap()
                .gap_1p5()
                .children(WELCOME_AGENTS.iter().map(|id| agent_chip(id, cx))),
        )
        .child(link)
}

fn muted(text: impl Into<SharedString>) -> impl IntoElement {
    Label::new(text).color(Color::Muted)
}

impl RenderOnce for Welcome {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let has_project = !self.repos.is_empty();
        let body = project_line(&self.repos).unwrap_or_else(|| {
            "Pick the folder of a git repository. Each task works in its own worktree of it."
                .to_owned()
        });
        let choose = {
            let run = self.on_choose.clone();
            action_button("welcome-choose", "Choose folder\u{2026}")
                .start_icon(button_icon("folder-plus"))
                .disabled(self.adding)
                .on_click(move |_: &ClickEvent, window, cx| run(window, cx))
        };
        let type_path = {
            let run = self.on_type_path.clone();
            quiet_button("welcome-type-path", "Type a path\u{2026}")
                .on_click(move |_: &ClickEvent, window, cx| run(window, cx))
        };
        let type_path = div()
            .debug_selector(|| "welcome-type-path".into())
            .child(type_path);
        let projects = h_flex().gap_1p5().child(choose).child(type_path);
        let target = settings_target(&self.repos).map(str::to_owned);
        let settings = {
            let run = self.on_settings.clone();
            let button = action_button("welcome-settings", "Open workflow settings")
                .start_icon(button_icon("settings"));
            match target {
                Some(id) => {
                    button.on_click(move |_: &ClickEvent, window, cx| run(id.clone(), window, cx))
                }
                None => button.disabled(true).tooltip(Tooltip::text(NO_PROJECT_TIP)),
            }
        };
        let stages_body = "Each task moves through stages, such as Spec, Plan, Implement and Review. Choose the stages and the agent of each one.";
        let card = SettingsCard::new(SeparatorInset::Tile)
            .child(step(
                1,
                has_project,
                "Choose a project",
                muted(body),
                Some(projects.into_any_element()),
                cx,
            ))
            .child(step(
                2,
                false,
                "Sign in to your agents",
                sign_in_body(cx),
                None,
                cx,
            ))
            .child(step(
                3,
                false,
                "Set up your workflow",
                muted(stages_body),
                Some(settings.into_any_element()),
                cx,
            ));
        let header = v_flex()
            .items_center()
            .gap_1()
            .child(
                img(SharedString::from("icons/natamux-mark.svg"))
                    .flex_none()
                    .size(px(40.))
                    .mb_2(),
            )
            .child(Headline::new("Welcome to Natamux").size(HeadlineSize::Medium))
            .child(muted(SUBTITLE));
        v_flex()
            .id("welcome")
            .size_full()
            .items_center()
            .px_4()
            .overflow_y_scroll()
            .child(
                v_flex()
                    .w_full()
                    .max_w(px(700.))
                    .py_8()
                    .gap_5()
                    .child(header)
                    .child(card)
                    .child(h_flex().w_full().justify_center().child(self.actions)),
            )
    }
}
