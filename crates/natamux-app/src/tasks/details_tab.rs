//! The Details tab (`TaskDetail.tsx`): the title block with its chips, the quiet and waiting
//! banners, the action row, then the sections Notes, Context and issue, Workspace, Pull request,
//! Usage, Subtasks, Tries, Details and Activity (the last four are in `details_lists.rs`).

use gpui::{AnyElement, FontWeight};
use natamux_core::tasks::dependencies::waits_text;
use natamux_proto::tasks::task::Task;
use ui::{Tooltip, prelude::*};

use super::DetailsPanel;
use crate::app::clock::now_ms;
use crate::app::links::open_link;
use crate::components::button_style::{
    action_button, busy as busy_button, button_icon, key_hint, quiet_button,
};
use crate::components::chips::{StateChip, label_chip, label_tag, tip_with_keys};
use crate::components::colors::signal;
use crate::components::detail_section::{DetailSection, field, field_fit};
use crate::components::icons::icon_path;
use crate::components::menu::icon_entry;
use crate::tasks::details_commands::{OnCommand, PanelCommand};
use crate::tasks::details_rules::{
    NO_NOTES, NO_WORKSPACE, PORTS_HINT, agent_button, background_quiet_banner,
    details_start_branch, github_failure, github_failure_text, ports_text, pull_request_label,
    pull_request_summary, quiet_banner,
};
use crate::tasks::task_attention::is_quiet;
use crate::tasks::task_rules::{actions_for, agent_action, context_text};
use crate::workspaces::no_workspace::DETACHED;
use crate::workspaces::remove_dialog_rules::remove_label;
use crate::workspaces::wrap_up_rules::is_finished_state;

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// Only the first click of a double click counts: the answer to it can put another button in the
/// same place, such as Block where Approve was.
pub(super) fn send(
    on: &OnCommand,
    command: PanelCommand,
) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
    let on = on.clone();
    move |event: &gpui::ClickEvent, window, cx| {
        if event.click_count() < 2 {
            on(command.clone(), window, cx);
        }
    }
}

/// "Subtask of T-0500": a click opens the parent.
fn parent_chip(parent: &str, on: &OnCommand, cx: &App) -> impl IntoElement {
    let (on, id) = (on.clone(), parent.to_owned());
    h_flex()
        .id("details-parent")
        .flex_none()
        .h(rems_from_px(20.0_f32))
        .px(rems_from_px(6.0_f32))
        .gap_1()
        .rounded_md()
        .border_1()
        .border_color(cx.theme().colors().border_variant)
        .cursor_pointer()
        .hover(|style| style.bg(cx.theme().colors().ghost_element_hover))
        .on_click(move |_, window, cx| on(PanelCommand::OpenTask(id.clone()), window, cx))
        .child(
            Label::new("Subtask of")
                .size(LabelSize::Small)
                .color(Color::Muted),
        )
        .child(
            Label::new(parent.to_owned())
                .size(LabelSize::Small)
                .color(Color::Accent)
                .buffer_font(cx),
        )
}

impl DetailsPanel {
    pub(super) fn fold(
        &self,
        id: &'static str,
        cx: &mut Context<Self>,
    ) -> impl Fn(bool, &mut Window, &mut App) + 'static {
        let on = self.on_command(cx);
        move |open, window, cx| on(PanelCommand::FoldSection { id, open }, window, cx)
    }

    pub(super) fn open_of(&self, id: &str, default: bool, cx: &App) -> bool {
        self.dashboard.read(cx).view().section_open(id, default)
    }

    pub(super) fn render_details(
        &mut self,
        task: &Task,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let on = self.on_command(cx);
        let waiting = self.dashboard.read(cx).data.waits_for(task);
        let mut parts = vec![
            self.title_block(task, &waiting, &on, cx).into_any_element(),
            self.notes(task, cx).into_any_element(),
        ];
        if let Some(summary) = &task.summary {
            parts.push(self.summary(summary, cx).into_any_element());
        }
        parts.push(self.context_section(task, cx).into_any_element());
        parts.push(self.workspace(task, &on, cx).into_any_element());
        if task.pr.is_some() {
            parts.push(self.pull_request(task, &on, cx).into_any_element());
        }
        parts.extend(self.lists(task, &on, window, cx));
        parts
    }

    fn title_block(
        &self,
        task: &Task,
        waiting: &[String],
        on: &OnCommand,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let now = now_ms();
        let parent = task.parent_id.as_deref().unwrap_or_default();
        let asks: Vec<AnyElement> = task
            .open_questions()
            .iter()
            .map(|question| self.own_question(parent, question, on, cx))
            .collect();
        let tone = signal(cx);
        let banner = |text: String| {
            div()
                .px_3()
                .py_2()
                .rounded_md()
                .border_1()
                .border_color(tone.tinted().border)
                .bg(tone.tinted().bg)
                .child(Label::new(text).size(LabelSize::Small))
        };
        let chips = h_flex()
            .flex_wrap()
            .gap_1p5()
            .child(StateChip::new(task.state))
            .children(task.parent_id.as_ref().map(|id| parent_chip(id, on, cx)))
            .when(task.priority != "normal", |this| {
                this.child(label_chip(capitalized(&task.priority)))
            })
            .children(task.labels.iter().map(|label| label_tag(label, false, cx)));
        v_flex()
            .p_3()
            .gap_2()
            .child(
                Label::new(task.title.clone())
                    .size(LabelSize::Large)
                    .weight(FontWeight::NORMAL),
            )
            .child(chips)
            .when(
                is_quiet(task, self.dashboard.read(cx).attention(now)),
                |this| {
                    let text = if task.background_since.is_some() {
                        background_quiet_banner(&task.updated_at, now, 0)
                    } else {
                        quiet_banner(&task.updated_at, now, 0)
                    };
                    this.child(banner(text))
                },
            )
            .children(waits_text(task, waiting).map(banner))
            .children(asks)
            .child(self.action_row(task, waiting, on))
    }

    /// The state actions without the one that asks first, then Start or Restart agent.
    fn action_row(&self, task: &Task, waiting: &[String], on: &OnCommand) -> impl IntoElement {
        let busy = self.shown.as_ref().is_some_and(|shown| shown.busy);
        let actions: Vec<_> = actions_for(task.state)
            .into_iter()
            .filter(|action| !action.confirm)
            .collect();
        let buttons = actions.into_iter().map(|action| {
            let label = action.label;
            let id = SharedString::from(format!("action-{}", action.event_type));
            let event = PanelCommand::TaskEvent(action.event_type);
            let mut button = busy_button(action_button(id, label), self.runs(&event))
                .label_size(LabelSize::Small)
                .disabled(busy)
                .on_click(send(on, event));
            if let Some(key) = action.hotkey {
                button = button
                    .key_binding(key_hint(&key.to_string(), busy))
                    .tooltip(tip_with_keys(label, &key.to_string()));
            }
            button.into_any_element()
        });
        let agent = agent_action(task.state, task.agent.as_deref()).map(|action| {
            let shown = agent_button(action, waiting, busy);
            let starting = self.runs(&PanelCommand::StartAgent);
            let button =
                action_button("details-agent", shown.label).start_icon(button_icon(shown.icon));
            busy_button(button, starting)
                .label_size(LabelSize::Small)
                .disabled(shown.disabled)
                .tooltip(Tooltip::text(shown.tip))
                .on_click(send(on, PanelCommand::StartAgent))
                .into_any_element()
        });
        h_flex()
            .flex_wrap()
            .gap_1p5()
            .children(buttons)
            .children(agent)
    }

    /// Where the task's context comes from, and its issue (moved from Progress, T-0257). The pull
    /// request has its own section.
    fn context_section(&self, task: &Task, cx: &mut Context<Self>) -> impl IntoElement {
        let context = task
            .context
            .as_ref()
            .map_or_else(|| "The task notes".to_owned(), context_text);
        let settings = self
            .shown
            .as_ref()
            .and_then(|shown| shown.settings.as_ref())
            .and_then(|settings| settings.as_ref().ok());
        let can_create = !is_finished_state(task.state)
            && settings.is_some_and(|loaded| {
                let tracker = &loaded.settings.tracker;
                tracker.kind == "github" && tracker.create_issue != "never"
            });
        let creates = task.issue.is_none() && can_create;
        let issue: AnyElement = match &task.issue {
            Some(issue) => {
                let url = issue.url.clone();
                quiet_button("issue-link", issue.key.clone())
                    .label_size(LabelSize::Small)
                    .truncate(true)
                    .on_click(move |_, _, cx| open_link(&url, cx))
                    .into_any_element()
            }
            None if can_create => {
                let on = self.on_command(cx);
                let creating = self.runs(&PanelCommand::CreateIssue);
                busy_button(action_button("create-issue", "Create issue"), creating)
                    .size(ButtonSize::Compact)
                    .label_size(LabelSize::Small)
                    .disabled(self.shown.as_ref().is_some_and(|shown| shown.busy))
                    .on_click(move |_, window, cx| on(PanelCommand::CreateIssue, window, cx))
                    .into_any_element()
            }
            None => Label::new("None").size(LabelSize::Small).into_any_element(),
        };
        DetailSection::new(
            "context",
            "Context and issue",
            self.open_of("context", true, cx),
            self.fold("context", cx),
        )
        .child(field("Context", Label::new(context).size(LabelSize::Small)))
        .child(if creates {
            field_fit("Issue", issue).into_any_element()
        } else {
            field("Issue", issue).into_any_element()
        })
    }

    fn notes(&self, task: &Task, cx: &mut Context<Self>) -> impl IntoElement {
        let (text, color) = if task.description.is_empty() {
            (NO_NOTES.to_owned(), Color::Muted)
        } else {
            (task.description.clone(), Color::Default)
        };
        DetailSection::new(
            "notes",
            "Notes",
            self.open_of("notes", true, cx),
            self.fold("notes", cx),
        )
        .child(Label::new(text).size(LabelSize::Small).color(color))
    }

    /// The agent's words from `natamux done --summary`.
    fn summary(&self, summary: &str, cx: &mut Context<Self>) -> impl IntoElement {
        DetailSection::new(
            "summary",
            "Summary",
            self.open_of("summary", true, cx),
            self.fold("summary", cx),
        )
        .child(Label::new(summary.to_owned()).size(LabelSize::Small))
    }

    fn workspace(&self, task: &Task, on: &OnCommand, cx: &mut Context<Self>) -> impl IntoElement {
        let section = DetailSection::new(
            "workspace",
            "Workspace",
            self.open_of("workspace", true, cx),
            self.fold("workspace", cx),
        );
        let busy = self.shown.as_ref().is_some_and(|shown| shown.busy);
        let Some(folder) = task.workspace.clone() else {
            let detached = task.main_checkout == Some(true);
            if detached || is_finished_state(task.state) {
                let text = if detached { DETACHED } else { NO_WORKSPACE };
                return section.child(Label::new(text).size(LabelSize::Small).color(Color::Muted));
            }
            return section.child(self.no_workspace(task, on, busy, cx));
        };
        let branch = task.branch.clone().unwrap_or_default();
        // A long branch or folder wraps, so its copy button stays in the panel.
        let mono = |text: String| {
            div()
                .flex_1()
                .min_w_0()
                .child(Label::new(text).size(LabelSize::Small).buffer_font(cx))
        };
        let copy = |id: &'static str, text: String, what: &'static str| {
            div().flex_none().child(
                IconButton::new(id, IconName::Copy)
                    .icon_size(IconSize::XSmall)
                    .tooltip(Tooltip::text(if what == "the branch name" {
                        "Copy the branch name"
                    } else {
                        "Copy the folder path"
                    }))
                    .on_click(send(on, PanelCommand::CopyText { text, what })),
            )
        };
        section
            .child(field(
                "Branch",
                h_flex()
                    .w_full()
                    .items_start()
                    .gap_1()
                    .child(mono(branch.clone()))
                    .child(copy("copy-branch", branch, "the branch name")),
            ))
            .child(field(
                "Folder",
                h_flex()
                    .w_full()
                    .items_start()
                    .gap_1()
                    .child(mono(folder.clone()))
                    .child(copy("copy-folder", folder, "the folder path")),
            ))
            .child(field(
                "Dev ports",
                h_flex()
                    .child(
                        Label::new(ports_text(&task.id))
                            .size(LabelSize::Small)
                            .buffer_font(cx),
                    )
                    .child(
                        Label::new(PORTS_HINT)
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    ),
            ))
            .child(workspace_buttons(on, busy, remove_label(task)))
    }

    /// "Start from branch" and Create workspace, for a task with no workspace.
    fn no_workspace(&self, task: &Task, on: &OnCommand, busy: bool, cx: &App) -> AnyElement {
        let shown = self.shown.as_ref();
        let list = shown.and_then(|shown| shown.branches.as_ref());
        let parent = task
            .parent_id
            .as_deref()
            .and_then(|id| self.dashboard.read(cx).data.task(id))
            .and_then(|parent| parent.branch.clone());
        let start = details_start_branch(parent.as_deref(), list);
        let picked = shown.and_then(|shown| shown.base.clone()).or(start);
        let many = list.is_some_and(|list| list.branches.len() > 1);
        let picker = many.then(|| {
            let options: Vec<String> = list.map(|list| list.branches.clone()).unwrap_or_default();
            let on = on.clone();
            let shown_text = picked.clone().unwrap_or_else(|| "HEAD".into());
            Button::new("details-base", shown_text)
                .style(ButtonStyle::Outlined)
                .label_size(LabelSize::Small)
                .end_icon(Icon::new(IconName::ChevronDown).size(IconSize::XSmall))
                .tooltip(Tooltip::text("Start from branch"))
                .on_click(move |event, window, cx| {
                    let on = on.clone();
                    let options = options.clone();
                    let menu = ui::ContextMenu::build(window, cx, move |menu, _, _| {
                        options.iter().fold(menu, |menu, branch| {
                            let (on, branch) = (on.clone(), branch.clone());
                            let entry = icon_entry(branch.clone(), "git-branch");
                            menu.item(entry.handler(move |window, cx| {
                                on(PanelCommand::PickBase(branch.clone()), window, cx)
                            }))
                        })
                    });
                    crate::components::menu::MenuLayer::open(menu, event.position(), window, cx);
                })
        });
        v_flex()
            .gap_2()
            .children(picker)
            .child(
                busy_button(
                    Button::new("details-create-workspace", "Create workspace"),
                    self.runs(&PanelCommand::CreateWorkspace),
                )
                .style(ButtonStyle::Outlined)
                .label_size(LabelSize::Small)
                .disabled(busy)
                .on_click(send(on, PanelCommand::CreateWorkspace)),
            )
            .into_any_element()
    }

    fn pull_request(
        &self,
        task: &Task,
        on: &OnCommand,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let url = task.pr.clone().unwrap_or_default();
        let link = url.clone();
        let busy = self.shown.as_ref().is_some_and(|shown| shown.busy);
        let failure = github_failure(task, &self.dashboard.read(cx).data.github_failures)
            .map(|failure| github_failure_text(failure, now_ms(), 0));
        DetailSection::new(
            "pull-request",
            "Pull request",
            self.open_of("pull-request", true, cx),
            self.fold("pull-request", cx),
        )
        .child(
            quiet_button("details-pr-link", pull_request_label(&url).to_owned())
                .label_size(LabelSize::Small)
                .start_icon(button_icon("external-link"))
                .truncate(true)
                .on_click(move |_, _, cx| open_link(&link, cx)),
        )
        .children(pull_request_summary(task).map(|summary| {
            Label::new(summary)
                .size(LabelSize::Small)
                .color(Color::Muted)
        }))
        .children(failure.map(|text| {
            Label::new(text)
                .size(LabelSize::Small)
                .color(Color::Warning)
        }))
        .child(
            busy_button(
                Button::new("details-check-pr", "Check now"),
                self.runs(&PanelCommand::CheckPullRequest),
            )
            .label_size(LabelSize::Small)
            .disabled(busy)
            .on_click(send(on, PanelCommand::CheckPullRequest)),
        )
    }
}

/// View changes and Remove workspace, under the workspace's fields.
fn workspace_buttons(on: &OnCommand, busy: bool, remove: &'static str) -> impl IntoElement + use<> {
    h_flex()
        .flex_wrap()
        .gap_2()
        .child(
            Button::new("details-view-changes", "View changes")
                .label_size(LabelSize::Small)
                .style(ButtonStyle::Outlined)
                .start_icon(Icon::from_path(icon_path("file-diff")).size(IconSize::Small))
                .on_click(send(on, PanelCommand::ViewChanges)),
        )
        .child(
            Button::new("details-remove-workspace", remove)
                .label_size(LabelSize::Small)
                .start_icon(Icon::from_path(icon_path("folder-minus")).size(IconSize::Small))
                .disabled(busy)
                .on_click(send(on, PanelCommand::RemoveWorkspace)),
        )
}
