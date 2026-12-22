//! The one-minute tick of the questions to a parent: which open ones go to the owner
//! (design-delegation, section 5.3).

use super::{Pending, Questions};
use crate::agents::question_rules::{find, questions_of};
use crate::tasks::service::is_task_ended;

impl Questions {
    pub(super) fn arm(&self) {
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

    /// Escalates each open question whose parent finished or lost its agent, or whose time is up.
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
            } else if self.agent_gone_twice(&each, parent_id) {
                Some("parent-no-agent")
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

    /// Whether the parent has no agent at this tick and had none at the last one: an agent that
    /// starts again is gone only for a moment. The shell of an agent that crashed stays open, so
    /// unlike at ask time an open shell is no reason to wait.
    fn agent_gone_twice(&self, question: &Pending, parent_id: &str) -> bool {
        let gone = !(self.options.reach_of)(parent_id).has_agent;
        let mut state = self.lock();
        let mut pending = state.pending.iter_mut();
        if let Some(kept) = pending.find(|each| each.id == question.id) {
            kept.agent_gone = gone;
        }
        gone && question.agent_gone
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
