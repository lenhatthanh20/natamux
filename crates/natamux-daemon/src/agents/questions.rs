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
    ANSWERED, ASKED, Answered, Ask, By, ESCALATED, MAX_ANSWER, MAX_QUESTION, PASSED_ON, ParentReach,
    QuestionError, Reply, answered_by, asked_in, checked, find, first_answer, parent_has_no_agent,
    question_id_of, questions_of, waited_for,
};
use crate::shared::event_bus::{DaemonMessage, EventBus};
use crate::shared::jobs::Clock;
use crate::shared::scheduler::{Scheduler, TimerId};
use crate::tasks::errors::TaskError;
use crate::tasks::service::{TaskService, is_task_ended};

#[path = "questions_tick.rs"]
mod tick;

fn no_question(question: &str, parent: &str) -> QuestionError {
    QuestionError::NoQuestion {
        question: question.into(),
        parent: parent.into(),
    }
}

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
    /// The parent had no agent at the last tick.
    agent_gone: bool,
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
                agent_gone: false,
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
                agent_gone: false,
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

    /// The id of the direct subtask of `parent_id` that a question id names.
    fn asker(&self, parent_id: &str, question_id: &str) -> Result<String, QuestionError> {
        let missing = || no_question(question_id, parent_id);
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
        Ok(subtask_id.to_string())
    }

    /// `POST /tasks/:id/answers` with `toOwner`: the parent cannot decide, so the question goes to
    /// the owner now. Gives who answered it before; None: it is with the owner. One that is there
    /// already only gets the parent's mark. Passing it on again writes nothing.
    pub fn pass_on(
        &self,
        parent_id: &str,
        question_id: &str,
    ) -> Result<Option<String>, QuestionError> {
        let subtask_id = self.asker(parent_id, question_id)?;
        let _writing = self.write_lock();
        let events = self.options.tasks.list_events(&subtask_id)?;
        let questions = questions_of(&events);
        let Some(question) = find(&questions, question_id) else {
            return Err(no_question(question_id, parent_id));
        };
        if question.answered_by.is_none() && !question.passed_on {
            if question.escalated {
                let mark = json!({ "id": question_id, "reason": PASSED_ON });
                let tasks = &self.options.tasks;
                tasks.record_event(&subtask_id, ESCALATED, mark, "system")?;
            } else {
                self.escalate(&subtask_id, question_id, PASSED_ON, &question.asked)?;
                self.forget(question_id);
            }
        }
        Ok(question.answered_by.clone())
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
        let subtask_id = self.asker(parent_id, question_id)?;
        let _writing = self.write_lock();
        let events = self.options.tasks.list_events(&subtask_id)?;
        let questions = questions_of(&events);
        let Some(question) = find(&questions, question_id) else {
            return Err(no_question(question_id, parent_id));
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
        } else {
            // A flag, so an answer older than this version is not told after an update.
            payload["tell"] = json!("parent");
        }
        let tasks = &self.options.tasks;
        tasks.record_event(&subtask_id, ANSWERED, payload, source)?;
        self.forget(question_id);
        Ok(Answered {
            answered: true,
            by: name.into(),
        })
    }

    /// The open question a task waits for now: a subtask's to its parent that went to the owner,
    /// or any other to the owner.
    pub fn waiting(&self, task: &Task) -> Option<String> {
        if task.state != TaskState::NeedsInput {
            return None;
        }
        let events = self.options.tasks.list_events(&task.id).ok()?;
        waited_for(task, &events).filter(|id| first_answer(&events, id).is_none())
    }

    /// A phone reply, which `paste` types into its terminal. When the task no longer waits for
    /// the question the page showed, nothing is typed and this gives who answered. Without one the
    /// reply is a new prompt, as an agent with no hooks stays in `needs-input` after its answer.
    /// The lock is held to the end of the paste, so of two answers at once, from any route, one
    /// goes through.
    pub fn reply_typed<E>(
        &self,
        task: &Task,
        reply: Reply,
        paste: impl FnOnce() -> Result<(), E>,
    ) -> Result<Option<String>, E> {
        let _writing = self.write_lock();
        let tasks = &self.options.tasks;
        let events = tasks.list_events(&task.id).unwrap_or_default();
        // Read again under the lock: the reply before this one may have moved the task.
        let now = tasks.get_task(&task.id).ok();
        let waits = now
            .and_then(|now| waited_for(&now, &events))
            .filter(|id| first_answer(&events, id).is_none());
        // A reply to another terminal of the task is no answer.
        let here = |id: &str| asked_in(&events, id).is_none_or(|own| own == reply.terminal);
        if let Some(seen) = reply.seen
            && here(seen)
            && waits.as_deref() != Some(seen)
        {
            let by = first_answer(&events, seen).map(answered_by);
            return Ok(Some(by.unwrap_or_else(|| "terminal".into())));
        }
        paste()?;
        if let Some(id) = waits.filter(|id| here(id)) {
            // The text of a reply that no other agent needs may hold a secret: not logged.
            let mut payload = json!({ "id": id, "by": "owner", "typed": true });
            if subtask_of(&id).is_some() {
                payload["answer"] = json!(reply.text.trim());
                payload["tell"] = json!("parent");
            }
            match tasks.record_event(&task.id, ANSWERED, payload, "human") {
                Ok(_) => self.forget(&id),
                Err(error) => eprintln!("The phone's answer to {id} is not logged: {error}"),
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
}

#[cfg(test)]
#[path = "questions_tests.rs"]
mod tests;
