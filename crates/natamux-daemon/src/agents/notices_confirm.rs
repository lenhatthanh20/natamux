//! What became of an owed line (docs/design-delegation.md, 3.8): whether the agent started a turn
//! on a typed one, and why one was not typed.

use natamux_proto::events::notice_reason::{CONFIRMING, FINISHED, NO_AGENT, UNKNOWN_PROGRAM};
use natamux_stages::notice_delivery::{
    NOTICE_HELD, NOTICE_UNCONFIRMED, hold_is_told, with_line_lost,
};

use super::*;

/// How long after a paste the hook of an agent may tell that its turn started.
pub const CONFIRM_MS: u64 = 5_000;

impl NoticeQueue {
    /// A hook told that the agent in a terminal took a prompt: the line typed there last arrived.
    /// This runs for each prompt, on the hook's thread.
    pub fn note_prompt(&self, task_id: &str, terminal: &str) {
        let waits = {
            let state = self.state();
            let wait = state.waits.get(task_id);
            wait.is_some_and(|wait| wait.terminal == terminal)
        };
        if waits && self.end_wait(task_id) {
            // Lines that came meanwhile. Not at once: this hook did not move the task yet, so it
            // still looks idle.
            self.try_at(task_id, self.options.scheduler.now() + HOLD_MS);
        }
    }

    /// Waits for the prompt hook of a line. Set before the paste: the hook may be faster than the
    /// record of the line.
    pub(super) fn await_prompt(&self, receiver: &str, terminal: &str) {
        let number = {
            let mut state = self.state();
            state.last_wait += 1;
            state.last_wait
        };
        let this = self.this.clone();
        let id = receiver.to_string();
        let timer = self.options.scheduler.after(CONFIRM_MS, move || {
            if let Some(queue) = this.upgrade() {
                let scheduler = Arc::clone(&queue.options.scheduler);
                scheduler.off_thread(move || queue.unconfirmed(&id, number));
            }
        });
        let wait = Wait {
            number,
            terminal: terminal.to_string(),
            timer,
        };
        self.state().waits.insert(receiver.to_string(), wait);
    }

    /// False when no line waits.
    pub(super) fn end_wait(&self, receiver: &str) -> bool {
        let wait = self.state().waits.remove(receiver);
        if let Some(wait) = &wait {
            self.options.scheduler.cancel(wait.timer);
        }
        wait.is_some()
    }

    /// No prompt hook came for the line of wait `number`: records it, so the line is owed again,
    /// once.
    pub(super) fn unconfirmed(&self, receiver: &str, number: u64) {
        let Some(gate) = self.gate(receiver) else {
            return;
        };
        let _held = guard(&gate);
        // The prompt hook, or the stop of the queue, may have come while this waited. Then a wait
        // there is the one of a newer line.
        let waits = {
            let state = self.state();
            let wait = state.waits.get(receiver);
            wait.is_some_and(|wait| wait.number == number)
        };
        if !waits || !self.end_wait(receiver) {
            return;
        }
        let tasks = &self.options.tasks;
        let Some(task) = tasks.task(receiver) else {
            return;
        };
        let events = with_line_lost(tasks.events(receiver));
        let subtasks = self.with_events(receiver);
        let mut owed = owed_of(&task, &events, &subtasks);
        self.add_stalls(&mut owed, &events, &subtasks);
        let mut newest_first = events.iter().rev();
        let line = newest_first.find(|stored| stored.event.kind == NOTICE_TYPED);
        // Something else may be owed too, which that line did not say.
        let again = line.is_some_and(|line| owed.was_in(&line.event.payload));
        self.log(receiver, NOTICE_UNCONFIRMED, json!({ "again": again }));
        self.later(receiver);
    }

    /// Records why an owed line waits, once per line and reason.
    pub(super) fn note_held(&self, receiver: &str, events: &[StoredEvent], reason: &str) {
        if !hold_is_told(events, reason) {
            self.log(receiver, NOTICE_HELD, json!({ "reason": reason }));
        }
    }

    fn log(&self, receiver: &str, kind: &str, payload: Value) {
        if let Err(error) = self.options.tasks.record(receiver, kind, payload) {
            eprintln!("The {kind} of {receiver} is not logged: {error}");
        }
    }

    /// Why a line is only recorded, and the program that runs in the place of an agent.
    pub(super) fn not_typed(&self, receiver: &str, plan: &Plan) -> (&'static str, Option<String>) {
        if plan.state.is_finished() {
            return (FINISHED, None);
        }
        match self.options.shells.program(receiver, &plan.terminal) {
            Some(program) => (UNKNOWN_PROGRAM, Some(program)),
            None => (NO_AGENT, None),
        }
    }

    /// Why a question that was asked just now is not typed, for its receipt. None: it was typed,
    /// or it goes in at once. Waits for a try that runs now, so it reads what became of the line.
    pub fn held_now(&self, receiver: &str, question: &str) -> Option<String> {
        let gate = self.gate(receiver)?;
        let _held = guard(&gate);
        let tasks = &self.options.tasks;
        let task = tasks.task(receiver)?;
        let events = tasks.events(receiver);
        let subtasks = self.with_events(receiver);
        let owed = owed_of(&task, &events, &subtasks);
        if owed.is_empty() {
            return recorded_reason(&events, question);
        }
        if self.state().waits.contains_key(receiver) {
            return Some(CONFIRMING.into());
        }
        let plan = self.plan(&task, &events, &subtasks, &owed);
        let reason = match plan.act {
            Act::Record => Some(self.not_typed(receiver, &plan).0),
            _ => plan.held.map(|held| held.reason),
        };
        reason.map(String::from)
    }
}

/// The reason in the newest `notice.typed` that lists a question. None: it was typed.
fn recorded_reason(events: &[StoredEvent], question: &str) -> Option<String> {
    let mut lines = events
        .iter()
        .rev()
        .filter(|stored| stored.event.kind == NOTICE_TYPED)
        .map(|stored| &stored.event.payload);
    let line = lines.find(|line| {
        let listed = line.get("questions").and_then(Value::as_array);
        listed.is_some_and(|listed| listed.iter().any(|id| id == question))
    })?;
    line.get("reason")?.as_str().map(String::from)
}
