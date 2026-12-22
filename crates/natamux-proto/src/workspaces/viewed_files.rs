//! The files of the Changes tab that a person marked as viewed (`/tasks/:id/viewed-files`).

use serde::{Deserialize, Serialize};

/// A mark. `changed`: the file is not as it was when it was marked.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ViewedFile {
    pub path: String,
    pub changed: bool,
}

/// The answer of `GET` and `PUT /tasks/:id/viewed-files`: every mark of the task.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ViewedFileList {
    pub files: Vec<ViewedFile>,
}

/// The body of `PUT /tasks/:id/viewed-files`: the `contentId` of the diff the person looked at,
/// or null to take the mark away.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkViewedInput {
    pub path: String,
    pub content_id: Option<String>,
}
