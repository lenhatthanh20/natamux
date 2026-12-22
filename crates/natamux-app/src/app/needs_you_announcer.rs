//! The screen-reader announcement of `features/app/NeedsYouAnnouncer.tsx`.

// GPUI has no live region to speak the text yet, so only the tests read it.
#![cfg_attr(not(test), allow(dead_code))]

use std::borrow::Borrow;
use std::collections::HashSet;

use natamux_proto::tasks::task::Task;

use crate::tasks::task_changes::task_of;

/// What a screen reader says, politely, when a task starts to wait for the user.
#[derive(Debug, Default)]
pub struct NeedsYouAnnouncer {
    /// The tasks that waited already. None before the first loaded update: those are not news.
    known: Option<HashSet<String>>,
    announcement: String,
}

impl NeedsYouAnnouncer {
    /// `waiting` is `needs_me_refs`. `loaded` is false until the task list has loaded: an empty
    /// list before that is not "nothing waits".
    pub fn update<T: Borrow<Task>>(&mut self, waiting: &[T], loaded: bool) {
        if !loaded {
            return;
        }
        let fresh: Vec<&Task> = match &self.known {
            None => Vec::new(),
            Some(known) => waiting
                .iter()
                .map(task_of)
                .filter(|task| !known.contains(&task.id))
                .collect(),
        };
        let ids = waiting.iter().map(|task| task_of(task).id.clone());
        self.known = Some(ids.collect());
        if !fresh.is_empty() {
            let lines: Vec<String> = fresh
                .iter()
                .map(|task| format!("{} needs you", task.title))
                .collect();
            self.announcement = lines.join(". ");
        }
    }

    /// The text of the last announcement; it stays until the next one.
    pub fn text(&self) -> &str {
        &self.announcement
    }
}

#[cfg(test)]
#[path = "needs_you_announcer_tests.rs"]
mod tests;
