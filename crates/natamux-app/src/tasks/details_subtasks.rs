//! The Subtasks section of the Details tab: a row per subtask with its state, stage, pull request
//! and result, the questions they ask (`details_questions.rs`), and Add a subtask.

use gpui::AnyElement;
use natamux_proto::tasks::task::Task;
use ui::prelude::*;

use super::DetailsPanel;
use crate::app::links::open_link;
use crate::components::button_style::{action_button, busy as busy_button};
use crate::components::chips::StateChip;
use crate::components::detail_section::DetailSection;
use crate::components::form::input_box;
use crate::tasks::details_commands::{OnCommand, PanelCommand};
use crate::tasks::details_rules::subtasks_aside;
use crate::tasks::subtask_rules::{SubtaskLine, subtask_line, subtasks_of};

fn small(text: impl Into<SharedString>) -> Label {
    Label::new(text).size(LabelSize::Small)
}

impl DetailsPanel {
    pub(super) fn subtasks(
        &self,
        task: &Task,
        on: &OnCommand,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let data = &self.dashboard.read(cx).data;
        let subtasks: Vec<(Task, SubtaskLine)> = subtasks_of(&task.id, &data.tasks)
            .into_iter()
            .map(|subtask| {
                let events = data.events.get(&subtask.id);
                let events = events.map(|(_, events)| events.as_slice());
                let line = subtask_line(subtask, &data.waits_for(subtask), events);
                (subtask.clone(), line)
            })
            .collect();
        let aside = {
            let tasks: Vec<Task> = subtasks.iter().map(|(task, _)| task.clone()).collect();
            subtasks_aside(&tasks)
        };
        let busy = self.shown.as_ref().is_some_and(|shown| shown.busy);
        let empty = self.subtask.text(cx).trim().is_empty();
        let rows: Vec<AnyElement> = subtasks
            .into_iter()
            .map(|(subtask, line)| self.subtask_row(&subtask, line, on, cx))
            .collect();
        let add = on.clone();
        let adding = self.runs(&PanelCommand::AddSubtask);
        let open = self.open_of("subtasks", true, cx);
        DetailSection::new("subtasks", "Subtasks", open, self.fold("subtasks", cx))
            .aside(aside)
            .children(rows)
            .child(
                h_flex()
                    .gap_2()
                    .child(div().flex_1().child(input_box(&self.subtask, cx)))
                    .child(
                        busy_button(action_button("details-add-subtask", "Add"), adding)
                            .label_size(LabelSize::Small)
                            .disabled(busy || empty)
                            .on_click(move |_, window, cx| {
                                add(PanelCommand::AddSubtask, window, cx)
                            }),
                    ),
            )
    }

    fn subtask_row(
        &self,
        subtask: &Task,
        line: SubtaskLine,
        on: &OnCommand,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = on.clone();
        let id = subtask.id.clone();
        let title = h_flex()
            .gap_2()
            .child(
                small(subtask.id.clone())
                    .color(Color::Muted)
                    .buffer_font(cx),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(small(subtask.title.clone()).truncate()),
            )
            .child(StateChip::new(subtask.state));
        let parent = subtask.parent_id.as_deref().unwrap_or_default();
        let questions = subtask.open_questions();
        let mut stage = line.stage.clone();
        let asks: Vec<AnyElement> = questions
            .iter()
            .map(|question| self.asking(parent, stage.take(), question, on, cx))
            .collect();
        v_flex()
            .id(SharedString::from(format!("subtask-{}", subtask.id)))
            .gap(px(1.))
            .rounded_sm()
            .cursor_pointer()
            .hover(|style| style.bg(cx.theme().colors().ghost_element_hover))
            .on_click(move |_, window, cx| open(PanelCommand::OpenTask(id.clone()), window, cx))
            .child(title)
            .when(questions.is_empty(), |row| {
                row.children(second_line(&subtask.id, line))
            })
            .children(asks)
            .into_any_element()
    }
}

/// "Implement · PR #851 open · What it did", on one line. None when there is nothing to say.
fn second_line(id: &str, line: SubtaskLine) -> Option<impl IntoElement> {
    let SubtaskLine {
        stage,
        pull_request,
        note,
    } = line;
    if stage.is_none() && pull_request.is_none() && note.is_none() {
        return None;
    }
    let muted = |text: String| small(text).color(Color::Muted).single_line();
    let before_link = stage.is_some();
    let before_note = before_link || pull_request.is_some();
    let link = pull_request.map(|(text, url)| {
        div()
            .id(SharedString::from(format!("subtask-pr-{id}")))
            .flex_none()
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                open_link(&url, cx);
            })
            .child(small(text).color(Color::Accent).single_line())
    });
    let dot = |shown: bool| shown.then(|| muted(" · ".into()));
    let link_dot = dot(before_link && link.is_some());
    let note_dot = dot(before_note && note.is_some());
    Some(
        h_flex()
            .min_w_0()
            .line_height(rems_from_px(17.0_f32))
            .children(stage.map(muted))
            .children(link_dot)
            .children(link)
            .children(note_dot)
            .children(note.map(|note| {
                div()
                    .flex_1()
                    .min_w_0()
                    .child(small(note).color(Color::Muted).truncate())
            })),
    )
}
