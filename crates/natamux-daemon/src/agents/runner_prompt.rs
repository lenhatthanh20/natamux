//! The first prompt of an agent, on one line.

use natamux_core::js::is_js_space;
use natamux_proto::tasks::task::Task;
use natamux_proto::terminals::text::plain_text;
use natamux_stages::issue::{ISSUE_NOTE, fence_of, imported_url};

/// JS `text.replace(/\s+/g, ' ').trim()`.
fn one_line(text: &str) -> String {
    text.split(is_js_space)
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The first prompt: the task title, then its description. On one line, because the shell runs
/// the command at the first line end. An imported issue's title and text go together inside a
/// fence longer than any run of backticks in them, so the text cannot end the fence.
pub fn first_prompt(task: &Task) -> String {
    let text = [one_line(&task.title), one_line(&task.description)]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" - ");
    if imported_url(&task.description).is_some() {
        let fence = fence_of(&text);
        return format!("{ISSUE_NOTE} {fence} {text} {fence}");
    }
    text
}

/// The prompt of a start: the task's first prompt when none is given, none for a bare resume.
pub(super) fn start_text(task: &Task, session: Option<&str>, prompt: Option<&str>) -> String {
    if session.is_some() && prompt.is_none() {
        return String::new();
    }
    let text = prompt.map_or_else(|| first_prompt(task), str::to_string);
    one_line(&plain_text(&text))
}
