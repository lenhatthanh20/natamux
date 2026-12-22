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
            wait.is_some_and(|(typed_in, _)| typed_in == terminal)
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
        let this = self.this.clone();
        let id = receiver.to_string();
        let timer = self.options.scheduler.after(CONFIRM_MS, move || {
            if let Some(queue) = this.upgrade() {
                let scheduler = Arc::clone(&queue.options.scheduler);
                scheduler.off_thread(move || queue.unconfirmed(&id));
            }
        });
        let wait = (terminal.to_string(), timer);
        self.state().waits.insert(receiver.to_string(), wait);
    }

    /// False when no line waits.
    pub(super) fn end_wait(&self, receiver: &str) -> bool {
        let wait = self.state().waits.remove(receiver);
        if let Some((_, timer)) = &wait {
            self.options.scheduler.cancel(*timer);
        }
        wait.is_some()
    }

    /// No prompt hook came: records it, so the line is owed again, once.
    fn unconfirmed(&self, receiver: &str) {
        let Some(gate) = self.gate(receiver) else {
            return;
        };
        let _held = guard(&gate);
        // The prompt hook, or the stop of the queue, may have come while this waited.
        if !self.end_wait(receiver) {
            return;
        }
        let tasks = &self.options.tasks;
        let Some(task) = tasks.task(receiver) else {
            return;
        };
        let events = with_line_lost(tasks.events(receiver));
        let again = !owed_of(&task, &events, &self.with_events(receiver)).is_empty();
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

    /// Why what a task is owed now is not typed yet, for the receipt of a question. None: nothing
    /// is owed, or it goes in at once.
    pub fn held_now(&self, receiver: &str) -> Option<&'static str> {
        let tasks = &self.options.tasks;
        let task = tasks.task(receiver)?;
        let events = tasks.events(receiver);
        let subtasks = self.with_events(receiver);
        let owed = owed_of(&task, &events, &subtasks);
        if owed.is_empty() {
            return None;
        }
        if self.state().waits.contains_key(receiver) {
            return Some(CONFIRMING);
        }
        let plan = self.plan(&task, &events, &subtasks, &owed);
        match plan.act {
            Act::Record => Some(self.not_typed(receiver, &plan).0),
            _ => plan.held.map(|held| held.reason),
        }
    }
}
