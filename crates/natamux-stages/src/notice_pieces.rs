//! The parts that the lines of the typing queue share, and the line of a failed subtask
//! (docs/design-delegation.md, section 3.5).

use natamux_proto::events::task_event::{RECORD_ONLY_EVENT_TYPES, StoredEvent};
use natamux_proto::stages::capabilities::stage_name_of_id;
use natamux_proto::tasks::task::Task;

use crate::actions::INTERRUPTED;
use crate::data_frame::data_frame;
use crate::notices::Piece;

/// The longest reason or summary in a notice, in characters.
pub const MAX_PIECE_CHARS: usize = 200;

pub(crate) fn text_of<'a>(stored: &'a StoredEvent, name: &str) -> Option<&'a str> {
    stored.event.payload.get(name)?.as_str()
}

pub(crate) fn of_kind<'a>(
    events: &'a [StoredEvent],
    kind: &'a str,
) -> impl Iterator<Item = &'a StoredEvent> {
    events
        .iter()
        .filter(move |stored| stored.event.kind == kind)
}

/// The newest summary since the parent last sent the subtask back: an older one is about the work
/// that it refused.
pub(crate) fn summary_of(events: &[StoredEvent]) -> Option<&str> {
    let sent_back = of_kind(events, "stage.reopened")
        .filter(|stored| stored.accepted && text_of(stored, "by") == Some("parent"))
        .last()
        .map_or(0, |stored| stored.seq);
    of_kind(events, "task.summarized")
        .filter(|stored| stored.seq > sent_back)
        .last()
        .and_then(|stored| text_of(stored, "summary"))
}

/// What the owner answered in the place of a parent, for the parent's agent.
pub(crate) fn owner_answers<'a>(
    subtask_id: &'a str,
    events: &'a [StoredEvent],
) -> impl Iterator<Item = Piece> + 'a {
    of_kind(events, "question.answered")
        .filter(|stored| text_of(stored, "tell") == Some("parent"))
        .filter_map(move |stored| {
            let id = text_of(stored, "id")?;
            let question = of_kind(events, "question.asked")
                .find(|asked| text_of(asked, "id") == Some(id))
                .and_then(|asked| text_of(asked, "message"))
                .unwrap_or_default();
            Some(Piece {
                id: id.into(),
                text: format!(
                    "The owner answered {id} of subtask {subtask_id} for you. Question: {} \
                     Answer: {}",
                    data_frame(subtask_id, &cut(question)),
                    cut(text_of(stored, "answer").unwrap_or_default())
                ),
                order: stored.seq,
            })
        })
}

/// Cut to MAX_PIECE_CHARS characters, the last one an ellipsis.
pub fn cut(text: &str) -> String {
    cut_to(text, MAX_PIECE_CHARS)
}

fn cut_to(text: &str, most: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= most {
        return text.into();
    }
    let mut kept: String = text.chars().take(most.saturating_sub(1)).collect();
    kept.push('…');
    kept
}

/// The text of a subtask's event: in the data frame, unless the daemon or the owner wrote it. An
/// escalated question comes from the daemon, but in the agent's words.
fn framed(id: &str, stored: &StoredEvent, text: &str) -> String {
    if stored.event.source == "agent" || text_of(stored, "questionId").is_some() {
        data_frame(id, text)
    } else {
        text.into()
    }
}

/// What a subtask asked the owner. The daemon's words about a sign-in quote the terminal.
pub(crate) fn asked_text(id: &str, stored: &StoredEvent) -> Option<String> {
    let question = stored.event.question()?;
    Some(with_quote(id, stored, &question).unwrap_or_else(|| framed(id, stored, &question)))
}

/// Whether the parent itself cancelled the subtask: it needs no line about that. The source tells
/// it from a cancel by the subtask's agent, which may send any `by`.
pub(crate) fn cancelled_by_parent(events: &[StoredEvent]) -> bool {
    of_kind(events, "task.cancelled")
        .filter(|stored| stored.accepted)
        .last()
        .is_some_and(|stored| {
            stored.event.source == "system" && text_of(stored, "by") == Some("parent")
        })
}

/// The daemon's own `agent.asked`, when a subtask in `needs-input` waits for it. Only the events
/// of the stages that wait count.
fn asked_by_daemon<'a>(task: &Task, events: &'a [StoredEvent]) -> Option<&'a StoredEvent> {
    let waiting = task.lanes_in_its_state();
    let moves = |stored: &&StoredEvent| {
        stored.accepted
            && stored.event.is_about(&waiting)
            && !RECORD_ONLY_EVENT_TYPES.contains(&stored.event.kind.as_str())
    };
    let newest = events.iter().rev().find(moves)?;
    (newest.event.kind == "agent.asked" && newest.event.source == "system").then_some(newest)
}

/// Whether the subtask waits only because a restart cut its turn. One restart can cut every
/// subtask, and only the owner's Resume ends that wait, so the parent needs no line about it.
pub(crate) fn cut_by_restart(task: &Task, events: &[StoredEvent]) -> bool {
    asked_by_daemon(task, events).is_some_and(|asked| text_of(asked, "reason") == Some(INTERRUPTED))
}

/// Whether the parent itself passed the question on to the owner.
pub(crate) fn passed_on(events: &[StoredEvent], question_id: &str) -> bool {
    of_kind(events, "question.escalated").any(|stored| {
        text_of(stored, "id") == Some(question_id) && text_of(stored, "reason") == Some("parent")
    })
}

/// Whether the subtask waits for the owner's answer to a question the parent passed on: a line
/// about that would cost the parent a turn for what it did itself.
pub(crate) fn waits_for_passed_on(task: &Task, events: &[StoredEvent]) -> bool {
    asked_by_daemon(task, events)
        .and_then(|asked| text_of(asked, "questionId"))
        .is_some_and(|id| passed_on(events, id))
}

/// The line of a failed subtask: why, and what the parent can do.
pub(crate) fn failed_text(task: &Task, events: &[StoredEvent]) -> String {
    let id = &task.id;
    let stage = stage_name_of_id(&task.stage);
    let failed = task.lanes_in_its_state();
    let cause = events
        .iter()
        .rev()
        .filter(|stored| stored.event.is_about(&failed))
        .find(|stored| matches!(stored.event.kind.as_str(), "agent.failed" | "stage.failed"))
        .map_or(String::new(), |stored| cause_of(id, stored));
    format!(
        "Subtask {id} failed at {stage}{cause}. Run natamux task show {id}. Start it again with \
         natamux agent start {id}, or cancel it with natamux task cancel {id}."
    )
}

/// `: <reason>`, and the last line of the agent's terminal when the reason does not quote it.
fn cause_of(id: &str, stored: &StoredEvent) -> String {
    let reason = stored.event.failure_reason();
    if let Some(text) = reason.and_then(|reason| with_quote(id, stored, reason)) {
        return format!(": {text}");
    }
    let reason = reason.map_or(String::new(), |reason| {
        format!(": {}", framed(id, stored, &cut(reason)))
    });
    let last = text_of(stored, "lastOutput")
        .and_then(|output| output.lines().next_back())
        .map(cut)
        .filter(|line| !line.is_empty())
        .map_or(String::new(), |line| {
            format!(". Last output: {}", data_frame(id, &line))
        });
    format!("{reason}{last}")
}

/// A text of the daemon with the `quote` of its event in the data frame. None: the event quotes
/// nothing, or an agent sent it, and then all its text goes into the frame.
fn with_quote(id: &str, stored: &StoredEvent, text: &str) -> Option<String> {
    let quote = text_of(stored, "quote").filter(|_| stored.event.source != "agent")?;
    Some(match text.split_once(&format!("\"{quote}\"")) {
        Some((before, after)) => quoting(id, before, quote, after),
        None => data_frame(id, &cut(text)),
    })
}

/// A text of the daemon with a line of the terminal in it. That line may hold any text, so it
/// goes into the data frame. What does not fit in the cap goes, the advice after the quote first.
fn quoting(id: &str, before: &str, quote: &str, after: &str) -> String {
    let room = MAX_PIECE_CHARS.saturating_sub(before.chars().count());
    let quote = cut_to(quote, room);
    let room = room.saturating_sub(quote.chars().count());
    let after = after.trim_end_matches('.');
    let after = if after.chars().count() <= room {
        after
    } else {
        ""
    };
    format!("{before}{}{after}", data_frame(id, &quote))
}

#[cfg(test)]
mod tests {
    use natamux_proto::tasks::task::TaskState;
    use serde_json::json;

    use super::*;
    use crate::notices::tests::{on, subtask};
    use crate::notices::{notice_text, owed_for_parent};

    /// A subtask in a group: stage "one" is in `state`, and stage "two" runs again.
    fn beside_a_running_stage(state: TaskState) -> Task {
        let mut task = subtask("T-0515", state);
        task.lanes.insert("one".into(), json!(state.name()));
        task.lanes.insert("two".into(), json!("running"));
        task
    }

    // A restart cut both stages, and the owner resumed only "two".
    #[test]
    fn a_stage_cut_by_a_restart_is_not_owed_when_another_stage_goes_on() {
        let cut = |stage: &str| json!({ "reason": INTERRUPTED, "stage": stage });
        let events = vec![
            on(1, "agent.asked", cut("one")),
            on(2, "agent.asked", cut("two")),
            on(3, "agent.resumed", json!({ "stage": "two" })),
        ];
        let task = beside_a_running_stage(TaskState::NeedsInput);
        assert!(owed_for_parent(&[], &[(task, events)]).is_empty());
    }

    #[test]
    fn a_line_tells_why_the_stage_that_waits_or_failed_does_so() {
        let of = |kind: &str| {
            let why = |stage: &str| json!({ "message": stage, "reason": stage, "stage": stage });
            [
                on(1, kind, why("one")),
                on(2, kind, why("two")),
                on(3, "agent.resumed", json!({ "stage": "two" })),
            ]
        };
        let asks = beside_a_running_stage(TaskState::NeedsInput);
        let text = notice_text(&asks, &of("agent.asked"));
        assert!(text.ends_with(": one."), "{text}");
        let failed = beside_a_running_stage(TaskState::Failed);
        let text = notice_text(&failed, &of("agent.failed"));
        assert!(text.contains(": one."), "{text}");
    }
}
