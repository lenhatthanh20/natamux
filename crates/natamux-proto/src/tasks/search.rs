//! The search of the text of every task: `GET /search`, `natamux task search`.

use serde::{Deserialize, Serialize};

/// The first line with the text in one place of a task.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct TaskHit {
    pub id: String,
    pub title: String,
    /// `title`, `notes`, `summary`, or the name of a stage file such as `spec.md`.
    pub place: String,
    /// From 1.
    pub line: u32,
    pub text: String,
}

/// The task with the newest update first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct TaskSearch {
    pub hits: Vec<TaskHit>,
    /// The search stopped at its limit, or out of time, before the last task.
    pub more: bool,
}
