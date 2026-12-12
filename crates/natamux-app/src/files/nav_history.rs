//! Go Back and Go Forward after a jump (T-0434). Each task keeps the places its jumps left, so
//! Go Back returns to the file, row and column before Go to Definition, as VS Code does. The
//! newest request also lives here: an older answer that comes late is dropped.

use std::collections::HashMap;

use gpui::{App, Global};

/// The places a task keeps on each side.
const MAX_PLACES: usize = 50;

/// A caret place: a file of a task's worktree, 0-based row and column in chars.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub path: String,
    pub row: u32,
    pub column: u32,
}

#[derive(Debug, Default)]
pub struct NavStacks {
    back: Vec<Place>,
    forward: Vec<Place>,
}

fn push_capped(stack: &mut Vec<Place>, place: Place) {
    if stack.last() == Some(&place) {
        return;
    }
    stack.push(place);
    if stack.len() > MAX_PLACES {
        stack.remove(0);
    }
}

impl NavStacks {
    /// A jump left `from`: Go Back returns there, and what Go Forward held is gone.
    pub fn jumped(&mut self, from: Place) {
        push_capped(&mut self.back, from);
        self.forward.clear();
    }

    pub fn pop_back(&mut self) -> Option<Place> {
        self.back.pop()
    }

    pub fn pop_forward(&mut self) -> Option<Place> {
        self.forward.pop()
    }

    /// Go Back left `place`: Go Forward returns there.
    pub fn keep_forward(&mut self, place: Place) {
        push_capped(&mut self.forward, place);
    }

    /// Go Forward left `place`: Go Back returns there, and Go Forward keeps its other places.
    pub fn keep_back(&mut self, place: Place) {
        push_capped(&mut self.back, place);
    }

    #[cfg(test)]
    pub fn can_back(&self) -> bool {
        !self.back.is_empty()
    }
}

/// The stacks of every task, and the number of the newest definition request.
#[derive(Default)]
pub struct NavHistory {
    tasks: HashMap<String, NavStacks>,
    request: u64,
    hint: u64,
}

impl Global for NavHistory {}

impl NavHistory {
    pub fn stacks<'a>(cx: &'a mut App, task_id: &str) -> &'a mut NavStacks {
        let history = cx.default_global::<NavHistory>();
        history.tasks.entry(task_id.to_owned()).or_default()
    }

    /// A new request: the number its answer must still be the newest by.
    pub fn next_request(cx: &mut App) -> u64 {
        let history = cx.default_global::<NavHistory>();
        history.request += 1;
        history.request
    }

    pub fn is_newest(cx: &mut App, request: u64) -> bool {
        cx.default_global::<NavHistory>().request == request
    }

    /// Hover hints count apart, so a hint never drops a jump or a usages answer.
    pub fn next_hint(cx: &mut App) -> u64 {
        let history = cx.default_global::<NavHistory>();
        history.hint += 1;
        history.hint
    }

    pub fn is_newest_hint(cx: &mut App, request: u64) -> bool {
        cx.default_global::<NavHistory>().hint == request
    }
}

#[cfg(test)]
#[path = "nav_history_tests.rs"]
mod tests;
