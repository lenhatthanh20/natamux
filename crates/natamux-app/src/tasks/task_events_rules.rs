//! The activity lines of a task (`features/tasks/task-events.ts`): one sentence per kind of event,
//! consecutive events of one kind grouped into a line, and the Timeline's list of lines.

// Ported with their tests (spec D14); the details panel calls them.
#![cfg_attr(not(test), allow(dead_code))]

use std::collections::BTreeMap;

use natamux_proto::events::notice_reason::reason_text;
use natamux_proto::events::task_event::{StoredEvent, TaskEvent};
use serde_json::{Map, Value};

use super::task_time::parse_iso_ms;

/// One short sentence for every kind of event in `EVENT_TYPES`; a test keeps the two in step.
const EVENT_SENTENCE: [(&str, &str); 70] = [
    ("task.created", "Task created"),
    ("task.readied", "Marked ready"),
    ("task.blocked", "Blocked"),
    ("task.unblocked", "Unblocked"),
    ("task.retried", "Retried"),
    ("task.cancelled", "Cancelled"),
    ("agent.started", "Agent started"),
    ("agent.asked", "Agent is waiting for you"),
    ("agent.resumed", "Agent resumed"),
    ("agent.finished", "Agent finished its turn"),
    ("agent.failed", "Agent failed"),
    ("review.approved", "Approved"),
    ("review.changes-requested", "Changes requested"),
    ("state.overridden", "State set by hand"),
    ("workspace.created", "Workspace created"),
    ("workspace.removed", "Workspace removed"),
    ("agent.active", "Agent is working"),
    ("git.committed", "Committed"),
    ("git.pushed", "Pushed"),
    ("pr.opened", "Pull request opened"),
    ("agent.launched", "Agent launched"),
    ("task.edited", "Details edited"),
    ("pr.merged", "Pull request merged"),
    ("pr.closed", "Pull request closed"),
    ("ci.passed", "Checks passed"),
    ("ci.failed", "Checks failed"),
    ("review.commented", "Review comment sent to the agent"),
    ("stage.started", "Stage started"),
    ("stage.reported", "Stage reported done"),
    ("stage.check-failed", "A stage check failed"),
    ("stage.checked", "Stage checks passed"),
    ("stage.approved", "Stage approved"),
    ("stage.passed", "Stage passed"),
    ("stage.failed", "Stage failed"),
    ("stage.reopened", "Sent back to an earlier stage"),
    ("stage.skipped", "Stage skipped"),
    ("context.fetched", "Context fetched"),
    ("issue.linked", "Issue linked"),
    ("issue.created", "Issue created"),
    ("agent.waiting", "Agent waits for its background work"),
    ("agent.stopped", "Agent stopped"),
    ("attachment.added", "File attached"),
    ("stage.workflow-set", "Workflow choice changed"),
    ("stage.ci-set", "CI check choice changed"),
    ("stage.ci-started", "CI check started"),
    ("stage.skip-set", "Skip choice changed"),
    ("stage.resume-set", "Planned resume changed"),
    ("workspace.failed", "Workspace failed"),
    ("agent.paused", "Agent paused while idle"),
    ("workspace.warning", "Workspace warning"),
    ("workspace.branch-changed", "Branch changed"),
    ("stage.ci-approved", "CI push approved"),
    (
        "stage.ci-approval-needed",
        "CI push waits for your approval",
    ),
    ("stage.ci-blocked", "CI push blocked"),
    ("agent.policy-blocked", "Agent start blocked"),
    ("question.asked", "Asked the parent"),
    ("question.escalated", "Question went to the owner"),
    ("question.answered", "Question answered"),
    ("task.summarized", "Summary written"),
    ("notice.typed", "Notice typed"),
    ("agent.gone", "Agent gone"),
    ("agent.unconfirmed", "Agent start not confirmed"),
    ("agent.resume-failed", "Agent did not come back"),
    ("agent.not-restored", "Agent not started again"),
    ("agent.interrupted", "Turn cut off by a restart"),
    ("task.messaged", "Message to the agent"),
    ("subtask.started", "Started by the parent"),
    ("notice.unconfirmed", "Notice not confirmed"),
    ("notice.held", "Notice held"),
    ("workspace.cleaned", "Cleanup script done"),
];

/// The name of a path of a branch by its id.
pub type PathNames = BTreeMap<String, String>;

pub const NO_ACTIVITY: &str = "No activity yet.";
pub const IGNORED_EVENT: &str = " (did not fit, ignored)";

pub fn event_sentence(kind: &str) -> Option<&'static str> {
    EVENT_SENTENCE
        .iter()
        .find(|(known, _)| *known == kind)
        .map(|(_, sentence)| *sentence)
}

/// A CI send back can go to the stage it came from, so "an earlier stage" would be wrong for it.
/// An event that chose a path of a branch ends with "-> <path name>"; without a name the id is
/// shown. A kind with no sentence reads as its own name.
pub fn describe_event(
    kind: &str,
    source: &str,
    payload: &Map<String, Value>,
    path_names: &PathNames,
) -> String {
    if let Some(sentence) = delegation_sentence(kind, source, payload) {
        return sentence;
    }
    if kind == "agent.paused"
        && let Some(minutes) = payload.get("idleMinutes").and_then(Value::as_u64)
    {
        return format!("Agent paused after {minutes} min idle");
    }
    // The line the typing queue typed, or recorded for the activity list only.
    if kind == "notice.typed"
        && let Some(text) = payload.get("text").and_then(Value::as_str)
        && !text.is_empty()
    {
        return match not_typed(payload) {
            Some(why) => format!("Notice not typed: {why}. {text}"),
            None => text.to_string(),
        };
    }
    let ci = payload.get("ci") == Some(&Value::Bool(true));
    let sentence = if kind == "stage.reopened" && ci {
        "Sent back by CI"
    } else if kind == "review.commented" && payload.contains_key("comments") {
        // A batch from the Comments list; a one-off send has `text`.
        "Review comments sent to the agent"
    } else {
        event_sentence(kind).unwrap_or(kind)
    };
    match payload.get("path").and_then(Value::as_str) {
        Some(path) if !path.is_empty() => {
            let name = path_names.get(path).map_or(path, String::as_str);
            format!("{sentence} → {name}")
        }
        _ => sentence.to_string(),
    }
}

/// Why a line of the typing queue is in the activity list only. None: it was typed.
fn not_typed(payload: &Map<String, Value>) -> Option<String> {
    let text = |key: &str| payload.get(key).and_then(Value::as_str);
    if let Some(program) = text("program") {
        return Some(format!("{program} is not a known agent"));
    }
    text("reason").map(|reason| reason_text(reason).to_string())
}

/// The sentences of the events between a subtask and its parent name the question or the message,
/// or who acted.
fn delegation_sentence(kind: &str, source: &str, payload: &Map<String, Value>) -> Option<String> {
    let text = |key: &str| payload.get(key).and_then(Value::as_str);
    match kind {
        "question.asked" => Some(format!("Asked the parent: {}", text("message")?)),
        "question.escalated" if text("reason") == Some("parent") => Some(format!(
            "The parent passed question {} on to the owner",
            text("id")?
        )),
        "question.escalated" => Some(format!(
            "Question {} went to the owner ({})",
            text("id")?,
            text("reason")?
        )),
        "question.answered" => {
            let by = match text("by")? {
                "parent" => "the parent",
                "owner" => "the owner",
                _ => "typing in the terminal",
            };
            Some(format!("Question {} answered by {by}", text("id")?))
        }
        "task.messaged" => {
            let by = match text("by")? {
                "parent" => "the parent",
                "agent" => "the task's own agent",
                _ => "the owner",
            };
            Some(format!("Message from {by}: {}", text("text")?))
        }
        // An agent that cancels its own task may send any `by`.
        "task.cancelled" if source != "agent" && text("by") == Some("parent") => {
            Some("Cancelled by the parent".into())
        }
        "stage.reopened" if text("by") == Some("parent") => Some("Sent back by the parent".into()),
        _ => None,
    }
}

/// The time of day with seconds in the local zone, like `09:05:07 AM`.
pub fn format_clock(iso_time: &str, offset_minutes: i32) -> String {
    let Some(ms) = parse_iso_ms(iso_time) else {
        return String::new();
    };
    let seconds = (ms + i64::from(offset_minutes) * 60_000)
        .div_euclid(1000)
        .rem_euclid(86_400);
    let (hour, minute, second) = (seconds / 3600, seconds % 3600 / 60, seconds % 60);
    let shown = match hour % 12 {
        0 => 12,
        other => other,
    };
    let suffix = if hour < 12 { "AM" } else { "PM" };
    format!("{shown:02}:{minute:02}:{second:02} {suffix}")
}

pub fn actor_of(source: &str) -> &'static str {
    match source {
        "human" => "You",
        "agent" => "Agent",
        _ => "Daemon",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityLine {
    /// The first event of the run, which keys the line.
    pub seq: u64,
    pub accepted: bool,
    pub kind: String,
    pub sentence: String,
    pub actor: &'static str,
    /// How many events in a row were the same.
    pub count: usize,
    /// The newest event of the run: its time is the time of the line.
    pub at: String,
    /// More about the newest event, such as the background work an agent waits for, or why a
    /// workspace could not be made.
    pub detail: Option<String>,
}

/// Why an agent failed, went away or did not come back, then the last lines its terminal showed.
fn agent_detail(event: &TaskEvent) -> Option<String> {
    const WITH_CAUSE: [&str; 5] = [
        "agent.failed",
        "agent.gone",
        "agent.unconfirmed",
        "agent.resume-failed",
        "agent.not-restored",
    ];
    if !WITH_CAUSE.contains(&event.kind.as_str()) {
        return None;
    }
    let text = |key: &str| event.payload.get(key).and_then(Value::as_str);
    let cause = text("reason").or_else(|| text("message"));
    let output = text("lastOutput").map(|lines| lines.replace('\n', " / "));
    let parts: Vec<&str> = [cause, output.as_deref()]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect();
    (!parts.is_empty()).then(|| parts.join(" \u{b7} "))
}

/// Why a notice waits, and what comes after one that did not arrive.
fn notice_detail(event: &TaskEvent) -> Option<String> {
    match event.kind.as_str() {
        "notice.held" => {
            let reason = event.payload.get("reason")?.as_str()?;
            Some(reason_text(reason).to_string())
        }
        "notice.unconfirmed" => {
            let again = event.payload.get("again") == Some(&Value::Bool(true));
            again.then(|| "it is typed once more when the agent is idle".to_string())
        }
        _ => None,
    }
}

fn detail_of(event: &TaskEvent) -> Option<String> {
    if matches!(
        event.kind.as_str(),
        "workspace.failed" | "workspace.warning" | "workspace.cleaned"
    ) {
        let message = event.payload.get("message")?.as_str()?;
        return (!message.is_empty()).then(|| message.to_string());
    }
    if matches!(event.kind.as_str(), "agent.policy-blocked" | "stage.failed") {
        let reason = event.payload.get("reason")?.as_str()?;
        return (!reason.is_empty()).then(|| reason.to_string());
    }
    if let Some(detail) = agent_detail(event).or_else(|| notice_detail(event)) {
        return Some(detail);
    }
    if event.kind == "workspace.branch-changed" {
        let to = event.payload.get("to")?.as_str()?;
        return Some(match event.payload.get("from").and_then(Value::as_str) {
            Some(from) => format!("{from} → {to}"),
            None => to.to_string(),
        });
    }
    // A question may come while background work runs on, and a turn end may leave a scheduled
    // prompt (T-0390).
    if event.kind == "agent.finished" {
        let next = event
            .payload
            .get("scheduled")
            .and_then(Value::as_array)
            .and_then(|prompts| prompts.first())
            .and_then(Value::as_str);
        return match (event.last_message(), next) {
            (Some(said), Some(next)) => Some(format!("{said} \u{b7} next: {next}")),
            (Some(said), None) => Some(said.to_string()),
            (None, next) => next.map(|next| format!("Finished its turn \u{b7} next: {next}")),
        };
    }
    if !matches!(event.kind.as_str(), "agent.waiting" | "agent.asked") {
        return None;
    }
    let entries: Vec<&str> = event
        .payload
        .get("waitingFor")?
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    (!entries.is_empty()).then(|| entries.join("; "))
}

/// Consecutive events of the same kind, from the same actor, become one line with a count, so
/// "Details edited" four times in a row reads as "Details edited ×4". Oldest first in, oldest
/// first out. Turn ends that say different things stay apart: the lanes of a parallel step may stop
/// one after the other, each for its own reason.
pub fn group_events<'a>(
    events: impl IntoIterator<Item = &'a StoredEvent>,
    path_names: &PathNames,
) -> Vec<ActivityLine> {
    let mut lines: Vec<ActivityLine> = Vec::new();
    for stored in events {
        let event = &stored.event;
        let actor = actor_of(&event.source);
        let detail = detail_of(event);
        let sentence = describe_event(&event.kind, &event.source, &event.payload, path_names);
        match lines.last_mut() {
            Some(last)
                if last.sentence == sentence
                    && last.actor == actor
                    && last.accepted == stored.accepted
                    && (event.kind != "agent.finished" || last.detail == detail) =>
            {
                last.count += 1;
                last.at = event.at.clone();
                if detail.is_some() {
                    last.detail = detail;
                }
            }
            _ => lines.push(ActivityLine {
                seq: stored.seq,
                accepted: stored.accepted,
                kind: event.kind.clone(),
                sentence,
                actor,
                count: 1,
                at: event.at.clone(),
                detail,
            }),
        }
    }
    lines
}

/// "Details edited ×4 · You". A blurred project hides what an agent said at the end of its turn,
/// also where a notice quotes it (`data_frame` of natamux-stages).
pub fn describe_line(line: &ActivityLine, blurred: bool) -> String {
    let sentence = match line.sentence.split_once("[from ") {
        Some((before, _)) if blurred => format!("{before}…"),
        _ => line.sentence.clone(),
    };
    let times = if line.count > 1 {
        format!(" ×{}", line.count)
    } else {
        String::new()
    };
    let detail = line
        .detail
        .as_ref()
        .filter(|_| !blurred || line.kind != "agent.finished")
        .map_or(String::new(), |detail| format!(": {detail}"));
    format!("{sentence}{times}{detail} · {}", line.actor)
}

/// The Activity section's lines, newest first. "Agent is working" lines, in logs written before
/// they were dropped, are not news.
pub fn timeline_lines(events: &[StoredEvent]) -> Vec<ActivityLine> {
    let shown = events
        .iter()
        .filter(|stored| stored.event.kind != "agent.active");
    let mut lines = group_events(shown, &PathNames::new());
    lines.reverse();
    lines
}

#[cfg(test)]
#[path = "task_events_rules_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "task_events_turn_end_tests.rs"]
mod turn_end_tests;
