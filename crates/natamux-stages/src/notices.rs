//! What a receiver task is owed by the typing queue, when to type it, and the line it gets
//! (docs/design-delegation.md, sections 3.1, 3.2, 3.4, 3.5). Pure: everything is derived from the
//! tasks and their event logs each time, nothing is kept.

use std::collections::{BTreeMap, HashSet};

use natamux_proto::events::task_event::{
    RECORD_ONLY_EVENT_TYPES, StoredEvent, WaitReason, wait_reason,
};
use natamux_proto::stages::capabilities::stage_name_of_id;
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_proto::terminals::text::plain_text;
use serde_json::{Value, json};

use crate::data_frame::data_frame;
use crate::subtasks_section::{pr_name, pr_note};

pub const NOTICE_TYPED: &str = "notice.typed";

/// The longest reason or summary in a notice, in characters.
pub const MAX_PIECE_CHARS: usize = 200;

const JOINER: &str = " | ";

/// A subtask state and its mark: the `seq` of its newest accepted event that is not record-only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pair {
    pub state: String,
    pub mark: u64,
    /// Done with an open pull request: the parent is owed one more line when it merges.
    pub pr_open: bool,
}

/// One piece of the line: a notice (its subtask id), a question or an answer (its question id).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub id: String,
    pub text: String,
    /// Notices: the mark. Questions and answers: the seq of their event.
    pub order: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Owed {
    pub notices: Vec<Piece>,
    pub questions: Vec<Piece>,
    pub answers: Vec<Piece>,
    /// The current pair of every subtask, for the next `notice.typed`.
    pub pairs: BTreeMap<String, Pair>,
}

impl Owed {
    pub fn is_empty(&self) -> bool {
        self.notices.is_empty() && self.questions.is_empty() && self.answers.is_empty()
    }

    pub fn extend(&mut self, other: Owed) {
        self.notices.extend(other.notices);
        self.questions.extend(other.questions);
        self.answers.extend(other.answers);
        self.pairs.extend(other.pairs);
    }
}

/// Whether an agent is in the receiver's main terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentHere {
    Running,
    Paused,
    /// The main shell waits to come back with its agent after a daemon restart: hold, as its
    /// first hook event tries again.
    Waiting,
    None,
}

/// Where the receiver's main agent is. `paused` wins over `comes_back`: a paused shell also
/// waits in the restore list with its agent, and only a wake brings it back.
pub fn agent_here(paused: bool, comes_back: bool, runs: bool, loading: bool) -> AgentHere {
    if paused {
        AgentHere::Paused
    } else if comes_back || (runs && loading) {
        AgentHere::Waiting
    } else if runs {
        AgentHere::Running
    } else {
        AgentHere::None
    }
}

/// What a try does with an owed line (3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Paste,
    Wake,
    /// Record `how: "none"`: the line shows in the activity list only.
    Record,
    Hold,
}

impl Act {
    pub fn how(self) -> Option<&'static str> {
        match self {
            Act::Paste => Some("paste"),
            Act::Wake => Some("wake"),
            Act::Record => Some("none"),
            Act::Hold => None,
        }
    }
}

/// The 3.2 table. `answer_waited_for`: an owed answer is the one the receiver waits for in
/// `needs-input`.
pub fn decide(state: TaskState, agent: AgentHere, answer_waited_for: bool) -> Act {
    let typed = match agent {
        AgentHere::Running => Act::Paste,
        AgentHere::Paused => Act::Wake,
        AgentHere::Waiting => Act::Hold,
        AgentHere::None => Act::Record,
    };
    match state {
        TaskState::Done | TaskState::Cancelled => Act::Record,
        TaskState::Idle => typed,
        TaskState::NeedsInput if agent == AgentHere::None || answer_waited_for => typed,
        _ => Act::Hold,
    }
}

fn text_of<'a>(stored: &'a StoredEvent, name: &str) -> Option<&'a str> {
    stored.event.payload.get(name)?.as_str()
}

fn of_kind<'a>(events: &'a [StoredEvent], kind: &'a str) -> impl Iterator<Item = &'a StoredEvent> {
    events
        .iter()
        .filter(move |stored| stored.event.kind == kind)
}

pub fn mark_of(events: &[StoredEvent]) -> u64 {
    events
        .iter()
        .filter(|stored| {
            stored.accepted && !RECORD_ONLY_EVENT_TYPES.contains(&stored.event.kind.as_str())
        })
        .map(|stored| stored.seq)
        .max()
        .unwrap_or(0)
}

fn pair_of(task: &Task, events: &[StoredEvent]) -> Pair {
    Pair {
        state: task.state.name().into(),
        mark: mark_of(events),
        pr_open: task.state == TaskState::Done && task.has_open_pull_request(),
    }
}

/// The ids every `notice.typed` of a log lists under `name`.
fn listed(events: &[StoredEvent], name: &str) -> HashSet<String> {
    of_kind(events, NOTICE_TYPED)
        .filter_map(|stored| stored.event.payload.get(name)?.as_array())
        .flatten()
        .filter_map(|id| id.as_str().map(String::from))
        .collect()
}

fn pair_in(payload: &Value) -> Option<Pair> {
    Some(Pair {
        state: payload.get("state")?.as_str()?.into(),
        mark: payload.get("mark")?.as_u64()?,
        pr_open: payload.get("prOpen").and_then(Value::as_bool) == Some(true),
    })
}

/// A notice is owed in these states only.
fn told(state: TaskState) -> bool {
    matches!(
        state,
        TaskState::Done | TaskState::Failed | TaskState::Cancelled | TaskState::NeedsInput
    )
}

/// Notices and questions owed to a parent (3.1). `subtasks`: each with its log, oldest first.
pub fn owed_for_parent(
    parent_events: &[StoredEvent],
    subtasks: &[(Task, Vec<StoredEvent>)],
) -> Owed {
    let newest = of_kind(parent_events, NOTICE_TYPED)
        .last()
        .and_then(|stored| stored.event.payload.get("subtasks"));
    let seen_questions = listed(parent_events, "questions");
    let mut owed = Owed::default();
    for (task, events) in subtasks {
        let pair = pair_of(task, events);
        let last = newest.and_then(|subtasks| pair_in(subtasks.get(&task.id)?));
        let same = |last: &Pair| last.state == pair.state && last.mark == pair.mark;
        let text = if told(task.state) && !last.as_ref().is_some_and(same) {
            Some(notice_text(task, events))
        } else if last.is_some_and(|last| last.pr_open) {
            merged_text(task)
        } else {
            None
        };
        if let Some(text) = text {
            owed.notices.push(Piece {
                id: task.id.clone(),
                text,
                order: pair.mark,
            });
        }
        owed.pairs.insert(task.id.clone(), pair);
        for (id, stored) in open_questions(events) {
            if !seen_questions.contains(&id) {
                let question = text_of(stored, "message").unwrap_or_default();
                owed.questions.push(Piece {
                    text: question_text(&task.id, &id, question),
                    id,
                    order: stored.seq,
                });
            }
        }
    }
    owed
}

/// Answers owed to a subtask (3.1): `by: "parent"` or `"owner"`, not listed in its own
/// `notice.typed`.
pub fn owed_for_subtask(subtask: &Task, events: &[StoredEvent]) -> Owed {
    let seen = listed(events, "answers");
    let mut owed = Owed::default();
    for stored in of_kind(events, "question.answered") {
        let (Some(id), Some(by)) = (text_of(stored, "id"), text_of(stored, "by")) else {
            continue;
        };
        if seen.contains(id) || !matches!(by, "parent" | "owner") {
            continue;
        }
        let who = match by {
            "owner" => "the owner",
            _ => text_of(stored, "from")
                .or(subtask.parent_id.as_deref())
                .unwrap_or("the parent"),
        };
        let answer = text_of(stored, "answer").unwrap_or_default();
        // The owner's answer is no other agent's text.
        let answer = match by {
            "owner" => answer.to_string(),
            _ => data_frame(who, answer),
        };
        owed.answers.push(Piece {
            id: id.into(),
            text: answer_text(id, who, &answer),
            order: stored.seq,
        });
    }
    owed
}

/// The questions to the parent in a subtask's log with no answer that closes them, by id.
fn open_questions(events: &[StoredEvent]) -> Vec<(String, &StoredEvent)> {
    of_kind(events, "question.asked")
        .filter(|stored| text_of(stored, "to") == Some("parent"))
        .filter_map(|stored| Some((text_of(stored, "id")?.to_string(), stored)))
        .filter(|(id, _)| !answered(events, id))
        .collect()
}

fn answered(events: &[StoredEvent], id: &str) -> bool {
    of_kind(events, "question.answered")
        .filter(|stored| text_of(stored, "id") == Some(id))
        .any(|stored| {
            text_of(stored, "by") != Some("terminal") || closed_by_terminal(events, id, stored.seq)
        })
}

/// 5.4: an answer typed in the terminal closes a question only when it was escalated and the
/// `needs-input` for it ended by an accepted `agent.resumed`.
fn closed_by_terminal(events: &[StoredEvent], id: &str, answered_seq: u64) -> bool {
    let mut escalations = of_kind(events, "question.escalated");
    let escalated = escalations.any(|stored| text_of(stored, "id") == Some(id));
    let resumed = of_kind(events, "agent.resumed")
        .filter(|stored| stored.accepted && stored.seq < answered_seq)
        .last();
    let Some(resumed) = resumed else {
        return false;
    };
    let asked = of_kind(events, "agent.asked")
        .filter(|stored| stored.accepted && stored.seq < resumed.seq)
        .last();
    escalated && asked.is_some_and(|asked| text_of(asked, "questionId") == Some(id))
}

/// The `needs-input` exception of 3.2: the receiver's newest accepted `agent.asked` waits for one
/// of the owed answers. A refused one (an escalation while the subtask waits for something else)
/// made nothing wait.
pub fn answer_waited_for(events: &[StoredEvent], owed: &Owed) -> bool {
    of_kind(events, "agent.asked")
        .filter(|stored| stored.accepted)
        .last()
        .and_then(|asked| text_of(asked, "questionId"))
        .is_some_and(|id| owed.answers.iter().any(|answer| answer.id == id))
}

/// Cut to MAX_PIECE_CHARS characters, the last one an ellipsis.
pub fn cut(text: &str) -> String {
    let text = text.trim();
    if text.chars().count() <= MAX_PIECE_CHARS {
        return text.into();
    }
    let mut kept: String = text.chars().take(MAX_PIECE_CHARS - 1).collect();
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

/// The first reason of a failed check: the daemon's line, then the output of the check command,
/// which runs the subtask's own code. The reason of a failed CI run has a workflow name, from a
/// file on the subtask's own branch.
fn check_reason(id: &str, reason: &str) -> String {
    let reason = cut(reason);
    if let Some(run) = reason.strip_prefix("CI ") {
        return format!("CI {}", data_frame(id, run));
    }
    match reason.split_once('\n') {
        Some((line, output)) => format!("{line} {}", data_frame(id, output)),
        None => reason,
    }
}

/// The notice line of a subtask in one of the four states (3.5); empty in any other.
pub fn notice_text(task: &Task, events: &[StoredEvent]) -> String {
    let id = &task.id;
    let stage = stage_name_of_id(&task.stage);
    let show = format!("Run natamux task show {id}.");
    match task.state {
        TaskState::Done => {
            let summary = of_kind(events, "task.summarized")
                .last()
                .and_then(|stored| text_of(stored, "summary"))
                .map(cut)
                .filter(|summary| !summary.is_empty())
                .map_or(String::new(), |summary| {
                    format!("{} ", data_frame(id, &summary))
                });
            format!("Subtask {id} done{}. {summary}{show}", pr_note(task))
        }
        TaskState::Failed => {
            let reason = events
                .iter()
                .rev()
                .find(|stored| {
                    matches!(stored.event.kind.as_str(), "agent.failed" | "stage.failed")
                })
                .and_then(|stored| Some((stored, stored.event.failure_reason()?)))
                .map_or(String::new(), |(stored, reason)| {
                    format!(": {}", framed(id, stored, &cut(reason)))
                });
            format!("Subtask {id} failed at {stage}{reason}. {show}")
        }
        TaskState::Cancelled => format!("Subtask {id} cancelled. {show}"),
        TaskState::NeedsInput => {
            let question = events
                .iter()
                .rev()
                .find_map(|stored| Some(framed(id, stored, &stored.event.question()?)));
            let what = match wait_reason(Some(events)) {
                WaitReason::CheckFailed { reasons } => match reasons.first() {
                    Some(first) => format!("checks failed twice ({})", check_reason(id, first)),
                    None => "checks failed twice".into(),
                },
                _ => question.unwrap_or_else(|| "a question".into()),
            };
            format!("Subtask {id} waits for the owner at {stage}: {what}.")
        }
        _ => String::new(),
    }
}

/// The line of a done subtask whose pull request merged after the parent read that it was open.
/// None: not merged.
fn merged_text(task: &Task) -> Option<String> {
    let merged = task.pr_status.as_ref()?.state == "merged";
    merged.then(|| {
        format!(
            "Subtask {}: {} is merged. Pull your branch to get its work.",
            task.id,
            pr_name(task)
        )
    })
}

pub fn question_text(subtask_id: &str, question_id: &str, question: &str) -> String {
    let question = data_frame(subtask_id, question);
    format!(
        "Subtask {subtask_id} asks you ({question_id}): {question} Answer with natamux reply \
         {question_id} \"<answer>\"."
    )
}

/// `who`: the parent id or `the owner`. `answer`: in the data frame when it is the parent's.
pub fn answer_text(question_id: &str, who: &str, answer: &str) -> String {
    format!("Answer to {question_id} from {who}: {answer}")
}

/// The one line (3.4): notices (oldest mark first), questions, answers, joined by ` | `, with no
/// escapes and no line breaks.
pub fn fold(owed: &Owed) -> String {
    let mut notices: Vec<&Piece> = owed.notices.iter().collect();
    notices.sort_by_key(|piece| piece.order);
    let pieces: Vec<&str> = notices
        .into_iter()
        .chain(&owed.questions)
        .chain(&owed.answers)
        .map(|piece| piece.text.as_str())
        .collect();
    let line = pieces
        .join(JOINER)
        .replace("\r\n", " ")
        .replace(['\r', '\n'], " ");
    plain_text(&line)
}

fn pairs_value(pairs: &BTreeMap<String, Pair>) -> Value {
    let map: serde_json::Map<String, Value> = pairs
        .iter()
        .map(|(id, pair)| {
            let mut value = json!({ "state": pair.state, "mark": pair.mark });
            if pair.pr_open {
                value["prOpen"] = json!(true);
            }
            (id.clone(), value)
        })
        .collect();
    Value::Object(map)
}

fn ids(pieces: &[Piece]) -> Vec<&str> {
    pieces.iter().map(|piece| piece.id.as_str()).collect()
}

/// The payload of the `notice.typed` that records `owed`, typed or not as `how` says.
pub fn typed_payload(owed: &Owed, how: &str) -> Value {
    json!({
        "subtasks": pairs_value(&owed.pairs),
        "questions": ids(&owed.questions),
        "answers": ids(&owed.answers),
        "text": fold(owed),
        "how": how,
    })
}

/// The first-start record of a parent (3.6): every subtask's current pair, every old question to
/// the parent as seen, nothing typed.
pub fn baseline_payload(subtasks: &[(Task, Vec<StoredEvent>)]) -> Value {
    let mut pairs = BTreeMap::new();
    let mut questions = Vec::new();
    for (task, events) in subtasks {
        pairs.insert(task.id.clone(), pair_of(task, events));
        questions.extend(
            of_kind(events, "question.asked")
                .filter(|stored| text_of(stored, "to") == Some("parent"))
                .filter_map(|stored| text_of(stored, "id")),
        );
    }
    json!({
        "subtasks": pairs_value(&pairs),
        "questions": questions,
        "answers": [],
        "text": "",
        "how": "baseline",
    })
}

#[cfg(test)]
#[path = "notices_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "notices_text_tests.rs"]
mod text_tests;
