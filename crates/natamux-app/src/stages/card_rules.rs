//! What one stage card shows (`StageCard.tsx`, `StageActions`, `StageNotices`): its chip, its
//! buttons in order, and its notices. Pure, so the views only draw what this says.

use std::collections::BTreeMap;

use natamux_core::events::moves::payload_string;
use natamux_proto::events::resume_plan::{PlanLimit, plan_limit};
use natamux_proto::events::task_event::{StoredEvent, TaskEvent, WaitReason, wait_reason};
use natamux_proto::stages::progress::{StageProgress, StageStatus};
use natamux_proto::stages::schema::{Stage, StageKind};
use natamux_proto::stages::terminal_lane::can_have_own_agent;
use natamux_proto::tasks::task::{Task, TaskState};

use crate::agents::limits_rules::resets_in;
use crate::tasks::task_time::parse_iso_ms;

/// The chip after a card's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardChip {
    /// The state of the current stage.
    State(TaskState),
    Done,
    Skipped,
    WillBeSkipped,
    NotStarted,
    NotTaken,
}

/// A button of the current stage, in the order the card shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardButton {
    /// First and wide. `anyway`: the stage needs input, and the key does not approve it.
    Approve {
        anyway: bool,
    },
    AnswerInTerminal,
    Resume,
    PickAgent,
    StartAgent,
    MarkAsDone,
    /// Not a button: what finishes a stage that waits for a person or a pull request.
    FinishedWhen,
    Start,
    Skip,
    SendBack,
}

/// A box under the chips of the current stage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CardNotice {
    /// The reasons of the last checks, or of the agent's failure. `failed`: in the failed tone.
    Reasons { failed: bool },
    /// Why the stage waits, when no reasons say it.
    Wait(WaitReason),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardFacts {
    pub chip: CardChip,
    pub buttons: Vec<CardButton>,
    pub notices: Vec<CardNotice>,
}

/// `STARTS_ITSELF`: review, manual and release stages wait for a person or a pull request.
pub fn starts_itself(kind: StageKind) -> bool {
    matches!(
        kind,
        StageKind::Context | StageKind::Agent | StageKind::Testing
    )
}

/// `marked`: a stage not reached yet that the task will skip.
pub fn card_chip(entry: &StageProgress, marked: bool) -> CardChip {
    match (entry.status, entry.state) {
        (StageStatus::Current, Some(state)) => CardChip::State(state),
        (StageStatus::Done, _) => CardChip::Done,
        (StageStatus::Skipped, _) => CardChip::Skipped,
        (StageStatus::NotTaken, _) => CardChip::NotTaken,
        (StageStatus::Upcoming, _) if marked => CardChip::WillBeSkipped,
        _ => CardChip::NotStarted,
    }
}

/// The buttons of the current stage (`StageActions`). `asked`: the wait is a question;
/// `can_answer`: the task's terminal is beside the panel.
pub fn card_buttons(
    entry: &StageProgress,
    kind: StageKind,
    asked: bool,
    can_answer: bool,
) -> Vec<CardButton> {
    if entry.status != StageStatus::Current {
        return Vec::new();
    }
    let state = entry.state;
    let is = |states: &[TaskState]| state.is_some_and(|state| states.contains(&state));
    let mut buttons = Vec::new();
    // An idle agent ended its turn without `natamux done`: the same choices as a question, but
    // nothing to answer.
    let stopped = is(&[TaskState::Idle, TaskState::NeedsInput]);
    if is(&[TaskState::Review, TaskState::Idle, TaskState::NeedsInput]) {
        buttons.push(CardButton::Approve { anyway: stopped });
    }
    let asking = state == Some(TaskState::NeedsInput);
    if asking && asked && can_answer {
        buttons.push(CardButton::AnswerInTerminal);
    }
    if stopped {
        buttons.push(CardButton::Resume);
    }
    if is(&[TaskState::Failed, TaskState::Idle, TaskState::NeedsInput]) && starts_itself(kind) {
        buttons.extend([CardButton::PickAgent, CardButton::StartAgent]);
    }
    if is(&[TaskState::Running, TaskState::Idle, TaskState::NeedsInput]) {
        buttons.push(CardButton::MarkAsDone);
    }
    if is(&[TaskState::Draft, TaskState::Ready]) {
        buttons.push(if starts_itself(kind) {
            CardButton::Start
        } else {
            CardButton::FinishedWhen
        });
    }
    buttons.extend([CardButton::Skip, CardButton::SendBack]);
    buttons
}

/// Why each current stage waits, by id: from its own events, as the stages of a group wait for
/// reasons of their own.
pub fn current_waits(
    progress: &[StageProgress],
    events: &[StoredEvent],
) -> BTreeMap<String, WaitReason> {
    progress
        .iter()
        .filter(|entry| entry.status == StageStatus::Current)
        .map(|entry| {
            let reason = wait_reason(Some(events), &[entry.stage.as_str()]);
            (entry.stage.clone(), reason)
        })
        .collect()
}

/// The boxes of the current stage (`StageNotices`): the reasons while the agent does not fix
/// them, else why a stage that needs input or failed waits.
pub fn card_notices(entry: &StageProgress, wait: &WaitReason) -> Vec<CardNotice> {
    if entry.status != StageStatus::Current {
        return Vec::new();
    }
    let failed = entry.state == Some(TaskState::Failed);
    if !entry.reasons.is_empty() {
        if entry.state == Some(TaskState::Running) {
            return Vec::new();
        }
        return vec![CardNotice::Reasons { failed }];
    }
    if !matches!(entry.state, Some(TaskState::NeedsInput | TaskState::Failed)) {
        return Vec::new();
    }
    // A failed stage whose events do not say why still says it failed.
    let own_reason = matches!(
        wait,
        WaitReason::Failed { .. } | WaitReason::CheckFailed { .. }
    );
    let reason = if failed && !own_reason {
        WaitReason::Failed { reason: None }
    } else {
        wait.clone()
    };
    vec![CardNotice::Wait(reason)]
}

/// Everything a card shows. `can_act`: the task is not finished, so the current stage has its
/// buttons.
pub fn card_facts(
    entry: &StageProgress,
    kind: StageKind,
    marked: bool,
    wait: &WaitReason,
    can_answer: bool,
    can_act: bool,
) -> CardFacts {
    let asked = matches!(wait, WaitReason::Asked { .. });
    CardFacts {
        chip: card_chip(entry, marked),
        buttons: if can_act {
            card_buttons(entry, kind, asked, can_answer)
        } else {
            Vec::new()
        },
        notices: card_notices(entry, wait),
    }
}

/// The plan limit that stopped the current stage, while its card can plan the resume after the
/// reset or cancel it. `events`: the accepted ones, oldest first. None when no reset time is known,
/// or when it is over and nothing is planned.
pub fn limit_to_wait_for<'a>(
    entry: &StageProgress,
    stage: &Stage,
    events: &'a [TaskEvent],
    now_ms: i64,
) -> Option<PlanLimit<'a>> {
    let failed = entry.status == StageStatus::Current && entry.state == Some(TaskState::Failed);
    if !failed || !can_have_own_agent(stage) {
        return None;
    }
    let limit = plan_limit(events.iter().rev(), &stage.id)?;
    (limit.planned || parse_iso_ms(limit.resets_at)? > now_ms).then_some(limit)
}

/// The button that plans the resume, or the line that stands in its place once it is planned.
pub fn reset_text(limit: &PlanLimit, now_ms: i64) -> String {
    let left = resets_in(Some(limit.resets_at), now_ms).unwrap_or_default();
    let over = parse_iso_ms(limit.resets_at).is_some_and(|at| at <= now_ms);
    match (limit.planned, over) {
        (true, true) => "The limit has reset. Resumes soon".into(),
        (true, false) => format!("Resumes after the limit resets, {left}"),
        (false, _) => format!("Resume after the reset, {left}"),
    }
}

/// A done task's done stages with no end of their own ended with the task (`ProgressTab.tsx`).
pub fn end_with_the_task(progress: &mut [StageProgress], task: &Task) {
    if task.state != TaskState::Done {
        return;
    }
    let open = progress
        .iter_mut()
        .filter(|entry| entry.status == StageStatus::Done && entry.ended_at.is_none());
    for entry in open {
        entry.ended_at = Some(task.updated_at.clone());
    }
}

/// A piece of a reason (`ReasonText`): plain text, or an address shown as a link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReasonPart {
    Text(String),
    /// A CI run's address shows as "view run", so the reason stays on one line.
    Link {
        url: String,
        shown: String,
    },
}

/// The punctuation that ends a sentence or closes a bracket is not part of the address.
const NOT_LAST: &[char] = &['.', ',', ';', ':', '!', '?', ')', ']', '}', '\'', '"'];

fn is_run(url: &str) -> bool {
    url.split("/actions/runs/")
        .nth(1)
        .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
}

/// Splits a reason at its http and https addresses.
pub fn reason_parts(text: &str) -> Vec<ReasonPart> {
    let mut parts = Vec::new();
    let mut rest = text;
    while let Some(at) = [rest.find("https://"), rest.find("http://")]
        .into_iter()
        .flatten()
        .min()
    {
        let tail = &rest[at..];
        let end = tail.find(char::is_whitespace).unwrap_or(tail.len());
        let url = tail[..end].trim_end_matches(NOT_LAST);
        let scheme = if url.starts_with("https://") { 8 } else { 7 };
        if url.len() <= scheme {
            parts.push(ReasonPart::Text(rest[..at + scheme].to_owned()));
            rest = &rest[at + scheme..];
            continue;
        }
        if at > 0 {
            parts.push(ReasonPart::Text(rest[..at].to_owned()));
        }
        let shown = if is_run(url) {
            "view run".to_owned()
        } else {
            url.to_owned()
        };
        parts.push(ReasonPart::Link {
            url: url.to_owned(),
            shown,
        });
        rest = &rest[at + url.len()..];
    }
    if !rest.is_empty() {
        parts.push(ReasonPart::Text(rest.to_owned()));
    }
    parts
}

/// The agent icon of a node: the stage's own agent, else the task's agent on a stage that runs
/// one (agent and testing stages). `true`: it is the task's agent.
pub fn node_agent(stage: &Stage, task_agent: &str) -> Option<(String, bool)> {
    match &stage.agent {
        Some(agent) => Some((agent.clone(), false)),
        None => can_have_own_agent(stage).then(|| (task_agent.to_owned(), true)),
    }
}

/// The agent that goes on with a stage that stopped, when nobody picks one: the one a person put
/// on it for this round, else its own or the task's.
pub fn agent_to_go_on<'a>(
    stage: &'a Stage,
    task_agent: &'a str,
    events: &'a [TaskEvent],
) -> &'a str {
    for event in events.iter().rev() {
        if payload_string(event, "stage") != Some(stage.id.as_str()) {
            continue;
        }
        if event.kind == "stage.started" {
            break;
        }
        let names = ["agent.launched", "agent.resumed"].contains(&event.kind.as_str());
        if let Some(agent) = payload_string(event, "agent").filter(|_| names) {
            return agent;
        }
    }
    stage.agent.as_deref().unwrap_or(task_agent)
}

/// The pick after a click on `clicked`: a click on the selected node closes it, any other node
/// becomes the pick. Nothing is selected until a click, the running stage too (owner,
/// 2026-11-01).
pub fn pick_after_click(picked: Option<&str>, clicked: &str) -> Option<String> {
    (picked != Some(clicked)).then(|| clicked.to_owned())
}

#[cfg(test)]
#[path = "card_rules_tests.rs"]
mod tests;
