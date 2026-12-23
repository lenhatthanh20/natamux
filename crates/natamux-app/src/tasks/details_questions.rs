//! The questions a subtask asks its parent, on Details (docs/design-delegation.md 5.4): the badge
//! with the age, the answer box, and the scroll to a question. The parent's agent may answer too:
//! the first answer counts.

use gpui::{AnyElement, Bounds, Focusable, KeyDownEvent, Pixels, canvas, point};
use natamux_proto::tasks::open_question::OpenQuestion;
use natamux_proto::tasks::task::Task;
use ui::prelude::*;

use super::DetailsPanel;
use crate::app::clock::now_ms;
use crate::components::button_style::{action_button, busy, key_hint, quiet_button};
use crate::components::chips::{ask_chip, ask_look};
use crate::components::form::{SettingsInput, text_editor};
use crate::components::scroll_rules::centred_offset;
use crate::components::toast_rules::ToastTone;
use crate::tasks::details_commands::{OnCommand, PanelCommand};
use crate::tasks::subtask_rules::{asks_text, oldest_question, told_text};
use crate::text_view::text_box::TextBox;

/// The rows of the answer box: it grows with the text up to the second number.
const ANSWER_LINES: (usize, usize) = (2, 8);
/// A long question shows this many lines in the row, and as many in the open box.
const FOLDED_LINES: usize = 2;
const OPEN_LINES: usize = 10;
const CLOSED_ELSEWHERE: &str = "Too late. The question is closed already.";

pub struct AnswerBox {
    question: String,
    text: TextBox,
    /// Its answer is on its way: the feed may close the question before the daemon replies.
    sending: bool,
}

impl AnswerBox {
    fn has_text(&self, cx: &App) -> bool {
        !self.text.text(cx).trim().is_empty()
    }
}

fn small(text: impl Into<SharedString>) -> Label {
    Label::new(text).size(LabelSize::Small)
}

/// The tinted box around a question and its answer.
fn ask_box(cx: &App) -> Div {
    ask_look(v_flex(), cx)
        .gap(rems_from_px(7.0_f32))
        .p(rems_from_px(8.0_f32))
        .rounded(rems_from_px(6.0_f32))
}

impl DetailsPanel {
    fn answers(&self, question: &str) -> Option<&TextBox> {
        let open = self.answer.as_ref()?;
        (open.question == question).then_some(&open.text)
    }

    /// The open box, then the parked ones, newest first.
    fn boxes_kept(&self) -> impl Iterator<Item = &AnswerBox> {
        self.answer.iter().chain(self.parked.iter().rev())
    }

    fn take_box(&mut self, question: &str) -> Option<AnswerBox> {
        if let Some(open) = self.answer.take_if(|open| open.question == question) {
            return Some(open);
        }
        let at = self
            .parked
            .iter()
            .position(|open| open.question == question)?;
        Some(self.parked.remove(at))
    }

    pub(super) fn answer_focused(&self, window: &Window, cx: &App) -> bool {
        let open = self.answer.as_ref();
        open.is_some_and(|open| open.text.is_focused(window, cx))
    }

    /// The text of the open answer box, for the flow tests.
    #[cfg(test)]
    pub fn answer_box(&self) -> Option<TextBox> {
        self.answer.as_ref().map(|open| open.text.clone())
    }

    /// The badge and Answer open the box with the caret in it; the badge and Cancel close it.
    /// Typed text of the box that was open is parked, and comes back with its question.
    pub fn toggle_answer(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.answers(&id).is_some() {
            self.answer = None;
        } else {
            let next = self.take_box(&id).unwrap_or_else(|| AnswerBox {
                question: id,
                text: text_editor("Your answer", Some(ANSWER_LINES), window, cx),
                sending: false,
            });
            let focus = next.text.focus_handle(cx);
            window.focus(&focus, cx);
            let before = self.answer.replace(next);
            self.parked.extend(before.filter(|open| open.has_text(cx)));
        }
        cx.notify();
    }

    /// The answer goes to the subtask as the owner's, and its parent is told.
    pub(super) fn send_answer(&mut self, task: &Task, question: String, cx: &mut Context<Self>) {
        let typed = self.answers(&question).map(|text| text.text(cx));
        let Some(typed) = typed.map(|text| text.trim().to_owned()) else {
            return;
        };
        if typed.is_empty() || self.busy() {
            return;
        }
        if let Some(open) = self.answer.as_mut() {
            open.sending = true;
        }
        let panel = cx.weak_entity();
        let parent = task.parent_id.as_ref().unwrap_or(&task.id).clone();
        let sent = question.clone();
        self.busy_call(
            cx,
            move |d, cx| {
                let answer = d.answer_question(&parent, &question, typed, cx);
                cx.spawn(async move |_, cx| {
                    let result = answer.await;
                    if result.is_err() {
                        panel
                            .update(cx, |panel, cx| panel.send_failed(&question, cx))
                            .ok();
                    }
                    result
                })
            },
            move |panel, _| {
                panel.take_box(&sent);
            },
        );
    }

    /// The box stays with its text, unless the question closed in the meantime.
    fn send_failed(&mut self, question: &str, cx: &mut Context<Self>) {
        let mut kept = self.answer.iter_mut().chain(&mut self.parked);
        if let Some(open) = kept.find(|open| open.question == question) {
            open.sending = false;
        }
        self.follow_answer(cx);
    }

    /// Whether the question waits for an answer. None when its subtask is not in the list.
    fn still_open(&self, question: &str, cx: &App) -> Option<bool> {
        let (id, _) = question.split_once('/')?;
        let asker = self.dashboard.read(cx).data.task(id)?;
        let mut waiting = asker.open_questions().iter();
        Some(waiting.any(|open| open.id == question))
    }

    /// The question of a box closed elsewhere: the box goes, and a toast keeps its text.
    pub(super) fn follow_answer(&mut self, cx: &mut Context<Self>) {
        // A list without the subtask (a new session) says nothing of its question.
        let closed: Vec<String> = self
            .boxes_kept()
            .filter(|open| !open.sending && self.still_open(&open.question, cx) == Some(false))
            .map(|open| open.question.clone())
            .collect();
        for question in closed {
            let Some(open) = self.take_box(&question) else {
                continue;
            };
            let typed = open.text.text(cx).trim().to_owned();
            if !typed.is_empty() {
                let detail = format!("Your answer: {typed}");
                self.dashboard.update(cx, |dashboard, cx| {
                    dashboard.toast(CLOSED_ELSEWHERE, ToastTone::Error, Some(detail), cx)
                });
            }
            cx.notify();
        }
    }

    /// The box closed with the caret in it: the panel takes the focus. With the focus on a view
    /// that is gone, no shortcut works until a click. The row of a question that closed is gone
    /// before the daemon replies to the answer, and the box with it.
    pub(super) fn follow_answer_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let drawn = self.answer.as_ref();
        let drawn = drawn.filter(|open| self.still_open(&open.question, cx) == Some(true));
        let open = drawn.map(|open| open.text.focus_handle(cx));
        if open == self.answer_focus {
            return;
        }
        if let Some(gone) = std::mem::replace(&mut self.answer_focus, open) {
            cx.defer_in(window, move |panel, window, cx| {
                if gone.is_focused(window) {
                    window.focus(&panel.focus, cx);
                }
            });
        }
    }

    /// Under a subtask's title: its stage and the badge, then the question, or its answer box.
    pub(super) fn asking(
        &self,
        parent: &str,
        stage: Option<String>,
        question: &OpenQuestion,
        on: &OnCommand,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = self.answers(&question.id).is_some();
        let (toggle, id) = (on.clone(), question.id.clone());
        let badge = ask_chip(asks_text(&question.at, now_ms()), cx)
            .id(SharedString::from(format!("ask-{id}")))
            .debug_selector(|| format!("ask-{id}"))
            .cursor_pointer()
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                toggle(PanelCommand::ToggleAnswer(id.clone()), window, cx)
            });
        v_flex()
            .relative()
            .children(self.seek_watch(&question.id, cx))
            .child(
                h_flex()
                    .mt(rems_from_px(2.0_f32))
                    .gap_2()
                    .children(stage.map(|stage| small(stage).color(Color::Muted)))
                    .child(div().flex_1())
                    .child(badge),
            )
            .child(if open {
                ask_box(cx)
                    .mt(rems_from_px(5.0_f32))
                    // A click in the box is not one on the row.
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(small(question.message.clone()).line_clamp(OPEN_LINES))
                    .children(self.answer_form(parent, &question.id, on, cx))
            } else {
                div()
                    .mt(rems_from_px(3.0_f32))
                    .line_height(rems_from_px(17.0_f32))
                    .child(small(question.message.clone()).line_clamp(FOLDED_LINES))
            })
            .into_any_element()
    }

    /// A question of the subtask whose Details show, under its chips.
    pub(super) fn own_question(
        &self,
        parent: &str,
        question: &OpenQuestion,
        on: &OnCommand,
        cx: &App,
    ) -> AnyElement {
        let form = self.answer_form(parent, &question.id, on, cx);
        let answer = form.is_none().then(|| {
            let (toggle, id) = (on.clone(), question.id.clone());
            let name = SharedString::from(format!("answer-{id}"));
            h_flex().child(
                action_button(name, "Answer")
                    .label_size(LabelSize::Small)
                    .on_click(move |_, window, cx| {
                        toggle(PanelCommand::ToggleAnswer(id.clone()), window, cx)
                    }),
            )
        });
        ask_box(cx)
            .child(small(asks_text(&question.at, now_ms())).color(Color::Warning))
            .child(small(question.message.clone()).line_clamp(OPEN_LINES))
            .children(form)
            .children(answer)
            .into_any_element()
    }

    /// The text box, who is told, and the buttons. None while the box of `question` is closed.
    fn answer_form(
        &self,
        parent: &str,
        question: &str,
        on: &OnCommand,
        cx: &App,
    ) -> Option<AnyElement> {
        let text = self.answers(question)?;
        let send = PanelCommand::SendAnswer(question.to_owned());
        let cancel = PanelCommand::ToggleAnswer(question.to_owned());
        let busy_now = self.shown.as_ref().is_some_and(|shown| shown.busy);
        let off = busy_now || text.text(cx).trim().is_empty();
        let (on_key, on_send, on_cancel) = (on.clone(), on.clone(), on.clone());
        let (key_send, key_cancel) = (send.clone(), cancel.clone());
        let buttons = h_flex()
            .gap(rems_from_px(6.0_f32))
            .child(
                busy(
                    action_button("answer-send", "Send answer"),
                    self.runs(&send),
                )
                .label_size(LabelSize::Small)
                .key_binding(key_hint("mod-enter", off))
                .disabled(off)
                .on_click(move |_, window, cx| on_send(send.clone(), window, cx)),
            )
            .child(
                quiet_button("answer-cancel", "Cancel")
                    .label_size(LabelSize::Small)
                    .on_click(move |_, window, cx| on_cancel(cancel.clone(), window, cx)),
            );
        let form = v_flex()
            .gap(rems_from_px(7.0_f32))
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                let command = match event.keystroke.key.as_str() {
                    "enter" if event.keystroke.modifiers.secondary() => &key_send,
                    "escape" => &key_cancel,
                    _ => return,
                };
                cx.stop_propagation();
                on_key(command.clone(), window, cx);
            })
            .child(SettingsInput::new(text).area())
            .child(small(told_text(parent)).color(Color::Muted))
            .child(buttons);
        Some(form.into_any_element())
    }

    /// The question count of the parent's card was clicked: the next draw looks for the row, and
    /// its answer box opens with the caret in it. A question with an answer half typed goes first.
    pub(super) fn seek_question(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(parent) = self.shown.as_ref().map(|shown| shown.task_id.clone()) else {
            return;
        };
        let tasks = &self.dashboard.read(cx).data.tasks;
        let typed = self.boxes_kept().find(|open| {
            let mut subtasks = tasks
                .iter()
                .filter(|task| task.parent_id.as_ref() == Some(&parent));
            open.has_text(cx)
                && subtasks.any(|task| {
                    let mut waiting = task.open_questions().iter();
                    waiting.any(|question| question.id == open.question)
                })
        });
        let typed = typed.map(|open| open.question.clone());
        let sought = typed.or_else(|| oldest_question(&parent, tasks));
        if let Some(question) = &sought {
            match self.answers(question).map(|text| text.focus_handle(cx)) {
                Some(focus) => window.focus(&focus, cx),
                None => self.toggle_answer(question.clone(), window, cx),
            }
        }
        self.seek = sought;
        cx.notify();
    }

    /// Tells where the row of the sought question is, once it is laid out.
    fn seek_watch(&self, question: &str, cx: &Context<Self>) -> Option<AnyElement> {
        if self.seek.as_deref() != Some(question) {
            return None;
        }
        let panel = cx.weak_entity();
        let watch = canvas(
            move |bounds, window, _| {
                window.on_next_frame(move |_, cx| {
                    panel.update(cx, |panel, cx| panel.sought(bounds, cx)).ok();
                });
            },
            |_, _, _, _| {},
        );
        Some(watch.absolute().size_full().into_any_element())
    }

    /// Puts the row in the middle of the panel, as `center_on` does with a whole section.
    fn sought(&mut self, row: Bounds<Pixels>, cx: &mut Context<Self>) {
        if self.seek.take().is_none() {
            return;
        }
        let view = self.scroll.bounds();
        // The row was drawn at the scroll of now.
        let top = row.top() - view.top() - self.scroll.offset().y;
        let offset = centred_offset(
            f32::from(view.size.height),
            f32::from(top),
            f32::from(row.size.height),
            f32::from(self.scroll.max_offset().y),
        );
        self.scroll.set_offset(point(px(0.), px(offset)));
        cx.notify();
    }
}

#[cfg(test)]
#[path = "details_questions_tests.rs"]
mod tests;
