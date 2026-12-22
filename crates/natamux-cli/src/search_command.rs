//! `natamux task search <text>`: finds an old task by a line of its text. For the user only: the
//! daemon refuses the token of a task.

use natamux_client::Method;
use natamux_proto::tasks::search::TaskSearch;
use natamux_proto::terminals::query::encode;

use crate::command::{Command, Line, UsageError, usage};
use crate::daemon::{Transport, parse};
use crate::execute::{Ctx, output};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchCommand {
    pub text: String,
    /// As typed: the daemon knows the range.
    pub limit: Option<String>,
    pub json: bool,
}

pub(crate) fn search_command(line: &Line) -> Result<Command, UsageError> {
    let text = line.rest.join(" ").trim().to_string();
    if text.is_empty() {
        return usage("A text is required: natamux task search \"daemon restart\"");
    }
    Ok(Command::TaskSearch(SearchCommand {
        text,
        limit: line.text("limit"),
        json: line.json,
    }))
}

pub(crate) async fn run<T: Transport>(
    search: &SearchCommand,
    cx: &mut Ctx<'_, T>,
) -> Result<(), String> {
    let mut path = format!("/search?text={}", encode(&search.text));
    if let Some(limit) = &search.limit {
        path.push_str(&format!("&limit={}", encode(limit)));
    }
    let body = cx.client.call(Method::GET, &path, None::<&()>).await?;
    let found: TaskSearch = parse(body, "task search")?;
    output(cx.io, search.json, &found, || format_search(&found));
    Ok(())
}

/// Each task once, with its lines below it.
fn format_search(found: &TaskSearch) -> String {
    let mut text = String::new();
    let mut last = "";
    for hit in &found.hits {
        if hit.id != last {
            text.push_str(&format!("{}  {}\n", hit.id, hit.title));
            last = &hit.id;
        }
        text.push_str(&format!("  {}:{}  {}\n", hit.place, hit.line, hit.text));
    }
    if found.hits.is_empty() {
        text.push_str("No task found.\n");
    }
    if found.more {
        text.push_str("There may be more. Use a longer text, or --limit <n> (up to 100).\n");
    }
    text
}
