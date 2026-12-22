//! A subtask's agent asks its parent (design-delegation section 5): question ids, answers, and
//! escalation to the owner, at ask time or by a one-minute tick. Everything is read from the
//! subtask's log, so a restart loses nothing.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use natamux_core::js::parse_iso_millis;
use natamux_proto::tasks::question::subtask_of;
use natamux_proto::tasks::task::{Task, TaskState};
use serde_json::{Map, Value, json};

use crate::agents::question_rules::{
    ANSWERED, ASKED, Answered, Ask, By, ESCALATED, MAX_ANSWER, MAX_QUESTION, ParentReach,
    QuestionError, checked, find, parent_has_no_agent, question_id_of, questions_of, text,
    waited_for,
};
use crate::shared::event_bus::{DaemonMessage, EventBus};
use crate::shared::jobs::Clock;
use crate::shared::scheduler::{Scheduler, TimerId};
use crate::tasks::errors::TaskError;
use crate::tasks::service::{TaskService, is_task_ended};

/// The id and state of a subtask, None for another task.
fn subtask_state(task: &Task) -> Option<(String, TaskState)> {
    task.parent_id.as_ref()?;
    Some((task.id.clone(), task.state))
}

pub type MinutesOf = dyn Fn(&Task) -> u64 + Send + Sync;
pub type ReachOf = dyn Fn(&str) -> ParentReach + Send + Sync;

pub struct QuestionsOptions {
    pub tasks: TaskService,
    pub bus: Arc<EventBus>,
    pub scheduler: Arc<Scheduler>,
    /// The length of one minute, in ms: of the tick and of `agents.askParentMinutes`.
    pub minute_ms: u64,
    /// Milliseconds since 1970, the clock of the events' `at`.
    pub now: Clock,
    /// `agents.askParentMinutes` of the subtask's project.
    pub minutes_of: Arc<MinutesOf>,
    /// By the parent's id: the agent in its receiver terminal (docs/design-delegation.md, 3.7).
    pub reach_of: Arc<ReachOf>,
}

/// A question to the parent that is not escalated nor answered: the tick watches it.
#[derive(Clone, Debug)]
struct Pending {
    subtask: String,
    id: String,
    at_ms: i64,
}

#[derive(Default)]
struct State {
    pending: Vec<Pending>,
    /// The last known state of each subtask, to see an `agent.resumed` leave `needs-input`.
    states: HashMap<String, TaskState>,
    timer: Option<TimerId>,
    subscription: Option<u64>,
    stopped: bool,
}

pub struct Questions {
    options: QuestionsOptions,
    state: Mutex<State>,
    /// Held while a log is read and written, so two calls never take the same id or both
    /// answer. Never held by a bus listener: a write may deliver messages on this thread.
    writing: Mutex<()>,
    this: Weak<Questions>,
}

impl Questions {
    pub fn new(options: QuestionsOptions) -> Arc<Questions> {
        Arc::new_cyclic(|this| Questions {
            options,
            state: Mutex::new(State::default()),
            writing: Mutex::new(()),
            this: this.clone(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn write_lock(&self) -> MutexGuard<'_, ()> {
        self.writing
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Reads the open questions from the logs, watches the bus, and checks once a minute.
    pub fn start(&self) {
        let this = self.this.clone();
        let subscription = self.options.bus.subscribe(move |message| {
            if let Some(this) = this.upgrade() {
                this.on_message(message);
            }
        });
        let subtasks = self.options.tasks.scan(subtask_state).unwrap_or_default();
        let mut pending = Vec::new();
        for (task_id, _) in &subtasks {
            pending.extend(self.pending_of(task_id));
        }
        {
            let mut state = self.lock();
            state.subscription = Some(subscription);
            state.stopped = false;
            // A message since the subscription is newer than the scan.
            for (task_id, task_state) in subtasks {
                state.states.entry(task_id).or_insert(task_state);
            }
            for each in pending {
                if !state.pending.iter().any(|known| known.id == each.id) {
                    state.pending.push(each);
                }
            }
        }
        self.arm();
    }

    pub fn stop(&self) {
        let mut state = self.lock();
        state.stopped = true;
        self.options.scheduler.clear(&mut state.timer);
        if let Some(id) = state.subscription.take() {
            self.options.bus.unsubscribe(id);
        }
    }

    fn pending_of(&self, task_id: &str) -> Vec<Pending> {
        let events = self.options.tasks.list_events(task_id).unwrap_or_default();
        questions_of(&events)
            .into_iter()
            .filter(|question| !question.escalated && question.answered_by.is_none())
            .map(|question| Pending {
                subtask: task_id.to_string(),
                id: question.id,
                at_ms: question.at_ms,
            })
            .collect()
    }

    fn forget(&self, question_id: &str) {
        self.lock().pending.retain(|each| each.id != question_id);
    }

    /// `POST /tasks/:id/questions`: records `question.asked` and gives its id. Escalates at once
    /// on `--escalate`, or when the parent is finished or has no agent.
    pub fn ask(&self, task_id: &str, ask: Ask) -> Result<String, QuestionError> {
        let tasks = &self.options.tasks;
        let task = tasks.get_task(task_id)?;
        let Some(parent_id) = task.parent_id else {
            return Err(QuestionError::NoParent(task_id.to_string()));
        };
        let message = checked(&ask.message, "message", MAX_QUESTION)?;
        let _writing = self.write_lock();
        let asked = tasks
            .list_events(task_id)?
            .iter()
            .filter(|stored| stored.event.kind == ASKED)
            .count();
        let id = format!("{task_id}/q{}", asked + 1);
        let mut payload = Map::new();
        payload.insert("id".into(), json!(id));
        payload.insert("to".into(), json!("parent"));
        payload.insert("message".into(), json!(message));
        if let Some(terminal) = ask.terminal {
            payload.insert("terminal".into(), json!(terminal));
        }
        if let Some(stage) = ask.stage {
            payload.insert("stage".into(), json!(stage));
        }
        let source = if ask.by_agent { "agent" } else { "human" };
        let recorded =
            tasks.record_event(task_id, ASKED, Value::Object(payload.clone()), source)?;
        let reason = if ask.escalate {
            Some("agent")
        } else {
            self.reason_at_ask(&parent_id)
        };
        match reason {
            Some(reason) => self.escalate(task_id, &id, reason, &payload)?,
            None => self.lock().pending.push(Pending {
                subtask: task_id.to_string(),
                id: id.clone(),
                at_ms: parse_iso_millis(&recorded.updated_at).unwrap_or(0),
            }),
        }
        Ok(id)
    }

    fn reason_at_ask(&self, parent_id: &str) -> Option<&'static str> {
        let tasks = &self.options.tasks;
        if is_task_ended(tasks, parent_id) {
            return Some("parent-finished");
        }
        let parent = tasks.get_task(parent_id).ok()?;
        let reach = (self.options.reach_of)(parent_id);
        parent_has_no_agent(&parent, reach).then_some("parent-no-agent")
    }

    /// Records `question.escalated`, then asks the owner with `agent.asked`. A subtask in a
    /// state that refuses the move still has its question escalated.
    fn escalate(
        &self,
        task_id: &str,
        id: &str,
        reason: &str,
        asked: &Map<String, Value>,
    ) -> Result<(), TaskError> {
        let tasks = &self.options.tasks;
        let escalated = json!({ "id": id, "reason": reason });
        tasks.record_event(task_id, ESCALATED, escalated, "system")?;
        let mut payload = Map::new();
        for key in ["message", "stage", "terminal"] {
            if let Some(value) = asked.get(key) {
                payload.insert(key.into(), value.clone());
            }
        }
        payload.insert("questionId".into(), json!(id));
        let input = json!({ "source": "system", "type": "agent.asked", "payload": payload });
        if let Err(error) = tasks.apply_event(task_id, Some(&input)) {
            eprintln!("Question {id} went to the owner, but {task_id} did not ask: {error}");
        }
        Ok(())
    }

    /// `POST /tasks/:id/answers`, `parent_id` the `:id`. The first answer wins; a later one
    /// writes nothing and names who answered.
    pub fn answer(
        &self,
        parent_id: &str,
        question_id: &str,
        answer: &str,
        by: By,
    ) -> Result<Answered, QuestionError> {
        let missing = || QuestionError::NoQuestion {
            question: question_id.to_string(),
            parent: parent_id.to_string(),
        };
        let Some(subtask_id) = subtask_of(question_id) else {
            return Err(missing());
        };
        let subtask = match self.options.tasks.get_task(subtask_id) {
            Ok(subtask) => subtask,
            Err(TaskError::NotFound(_)) => return Err(missing()),
            Err(error) => return Err(error.into()),
        };
        if subtask.parent_id.as_deref() != Some(parent_id) {
            return Err(missing());
        }
        let _writing = self.write_lock();
        let events = self.options.tasks.list_events(subtask_id)?;
        let questions = questions_of(&events);
        let Some(question) = find(&questions, question_id) else {
            return Err(missing());
        };
        let answer = checked(answer, "answer", MAX_ANSWER)?;
        if let Some(first) = &question.answered_by {
            return Ok(Answered {
                answered: false,
                by: first.clone(),
            });
        }
        let (name, source) = match by {
            By::Parent => ("parent", "agent"),
            By::Owner => ("owner", "human"),
        };
        let mut payload = json!({ "id": question_id, "answer": answer, "by": name });
        if by == By::Parent {
            payload["from"] = json!(parent_id);
        }
        let tasks = &self.options.tasks;
        tasks.record_event(subtask_id, ANSWERED, payload, source)?;
        self.forget(question_id);
        Ok(Answered {
            answered: true,
            by: name.into(),
        })
    }

    /// The open question a subtask waits for now, None for another task.
    pub fn waiting(&self, task: &Task) -> Option<String> {
        task.parent_id.as_ref()?;
        let events = self.options.tasks.list_events(&task.id).ok()?;
        let questions = questions_of(&events);
        let question = find(&questions, waited_for(task, &events)?)?;
        question.answered_by.is_none().then(|| question.id.clone())
    }

    /// A phone reply, which `paste` types into `terminal`. `seen` is the question the page
    /// showed: when it has an answer by now, nothing is typed and this gives who answered.
    /// Without it the reply is a new prompt, as an agent with no hooks stays in `needs-input`
    /// after its answer. The lock is held to the end of the paste, so of two answers at once,
    /// from any route, one goes through.
    pub fn reply_typed<E>(
        &self,
        task: &Task,
        terminal: &str,
        seen: Option<&str>,
        paste: impl FnOnce() -> Result<(), E>,
    ) -> Result<Option<String>, E> {
        if task.parent_id.is_none() {
            return paste().map(|()| None);
        }
        let _writing = self.write_lock();
        let tasks = &self.options.tasks;
        let events = tasks.list_events(&task.id).unwrap_or_default();
        // Read again under the lock: the reply before this one may have moved the task.
        let now = tasks.get_task(&task.id).ok();
        let waits = now.as_ref().and_then(|now| waited_for(now, &events));
        let questions = questions_of(&events);
        let question = seen
            .or(waits)
            .and_then(|id| find(&questions, id))
            .filter(|question| text(&question.asked, "terminal").is_none_or(|own| own == terminal));
        let answered = question.and_then(|question| question.answered_by.clone());
        if seen.is_some() && answered.is_some() {
            return Ok(answered);
        }
        paste()?;
        if answered.is_none()
            && let Some(question) = question
            && Some(question.id.as_str()) == waits
        {
            let payload = json!({ "id": question.id, "by": "terminal" });
            if let Err(error) = tasks.record_event(&task.id, ANSWERED, payload, "system") {
                eprintln!(
                    "The phone's answer to {} is not logged: {error}",
                    question.id
                );
            }
        }
        Ok(None)
    }

    fn on_message(&self, message: &DaemonMessage) {
        match message {
            DaemonMessage::TaskCreated { task } | DaemonMessage::TaskChanged { task } => {
                if task.parent_id.is_some() {
                    self.lock().states.insert(task.id.clone(), task.state);
                }
            }
            DaemonMessage::TaskUpdated {
                task,
                event,
                accepted,
                ..
            } => {
                if task.parent_id.is_none() {
                    return;
                }
                let before = self.lock().states.insert(task.id.clone(), task.state);
                let left = *accepted
                    && event.kind == "agent.resumed"
                    && before == Some(TaskState::NeedsInput)
                    && task.state != TaskState::NeedsInput;
                if left {
                    let (this, task_id) = (self.this.clone(), task.id.clone());
                    // Reads and writes the log: not on the thread that delivers messages.
                    self.options.scheduler.off_thread(move || {
                        if let Some(this) = this.upgrade() {
                            this.answered_in_terminal(&task_id);
                        }
                    });
                }
            }
            DaemonMessage::TaskDeleted { task_id } => {
                let mut state = self.lock();
                state.states.remove(task_id);
                state.pending.retain(|each| each.subtask != *task_id);
            }
            _ => {}
        }
    }

    /// The subtask left `needs-input` through `agent.resumed`: the owner typed the answer. Closes
    /// the escalated question its newest `agent.asked` was for (design 5.4).
    fn answered_in_terminal(&self, task_id: &str) {
        let _writing = self.write_lock();
        let Ok(events) = self.options.tasks.list_events(task_id) else {
            return;
        };
        let newest = events
            .iter()
            .rev()
            .find(|stored| stored.accepted && stored.event.kind == "agent.asked");
        let Some(question_id) = newest.and_then(question_id_of) else {
            return;
        };
        let questions = questions_of(&events);
        let Some(question) = find(&questions, question_id) else {
            return;
        };
        if !question.escalated || question.answered_by.is_some() {
            return;
        }
        let payload = json!({ "id": question_id, "by": "terminal" });
        let tasks = &self.options.tasks;
        if let Err(error) = tasks.record_event(task_id, ANSWERED, payload, "system") {
            eprintln!("The answer to {question_id} typed in the terminal is not logged: {error}");
        }
    }

    fn arm(&self) {
        let mut state = self.lock();
        if state.stopped {
            return;
        }
        let this = self.this.clone();
        let timer = self
            .options
            .scheduler
            .after(self.options.minute_ms, move || {
                if let Some(this) = this.upgrade() {
                    this.tick();
                }
            });
        state.timer = Some(timer);
    }

    fn tick(&self) {
        // No thread for an empty round.
        if !self.lock().pending.is_empty() {
            let this = self.this.clone();
            self.options.scheduler.off_thread(move || {
                if let Some(this) = this.upgrade() {
                    this.check();
                }
            });
        }
        self.arm();
    }

    /// Escalates each open question whose parent finished, or whose time is up.
    pub fn check(&self) {
        let now = (self.options.now)();
        let pending = self.lock().pending.clone();
        for each in pending {
            let Ok(subtask) = self.options.tasks.get_task(&each.subtask) else {
                self.forget(&each.id);
                continue;
            };
            let Some(parent_id) = subtask.parent_id.as_deref() else {
                continue;
            };
            let reason = if is_task_ended(&self.options.tasks, parent_id) {
                Some("parent-finished")
            } else {
                let minutes = (self.options.minutes_of)(&subtask);
                let wait = minutes.saturating_mul(self.options.minute_ms);
                let wait = i64::try_from(wait).unwrap_or(i64::MAX);
                let due = each.at_ms.saturating_add(wait);
                (now >= due).then_some("timeout")
            };
            if let Some(reason) = reason {
                self.escalate_pending(&each, reason);
            }
        }
    }

    fn escalate_pending(&self, pending: &Pending, reason: &str) {
        let _writing = self.write_lock();
        self.forget(&pending.id);
        let tasks = &self.options.tasks;
        let events = tasks.list_events(&pending.subtask).unwrap_or_default();
        let questions = questions_of(&events);
        let Some(question) = find(&questions, &pending.id) else {
            return;
        };
        if question.escalated || question.answered_by.is_some() {
            return;
        }
        if let Err(error) = self.escalate(&pending.subtask, &pending.id, reason, &question.asked) {
            eprintln!("Question {} did not go to the owner: {error}", pending.id);
        }
    }
}

#[cfg(test)]
#[path = "questions_tests.rs"]
mod tests;
