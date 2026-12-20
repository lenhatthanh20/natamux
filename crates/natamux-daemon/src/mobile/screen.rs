//! The terminals of a task for the phone (T-0485): which are open, and the screen of one as rows
//! of styled runs.

use hyper::StatusCode;
use natamux_proto::tasks::task::Task;
use natamux_proto::terminals::messages::MAIN_TERMINAL;
use natamux_screen::{Run, RunColor};
use serde_json::{Map, Value, json};

use crate::http::errors::{Answer, error_answer};
use crate::http::routes::terminals::{agent_shells, lane_of, terminal_issues};
use crate::http::server::{AppState, query_value};
use crate::terminals::service_rows::ScreenRows;

pub(super) const SCREEN_ROWS: usize = 80;

/// The terminal a request names, "1" when it names none. The name rule of the desktop routes.
pub(super) fn terminal_name(given: Option<&Value>) -> Result<String, Box<Answer>> {
    match given {
        None => Ok(MAIN_TERMINAL.to_string()),
        Some(Value::String(name)) if terminal_issues(name).is_empty() => Ok(name.clone()),
        Some(_) => Err(Box::new(error_answer(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "A terminal is named by a number.",
        ))),
    }
}

/// `?terminal=` and `?rev=` of a screen read. A phone page from before T-0498 also sends `cols`,
/// `rows` and `fit`: they are ignored, since a read never sizes the shell.
pub(super) fn screen_query(query: &str) -> Result<(String, Option<String>), Box<Answer>> {
    let terminal = terminal_name(query_value(query, "terminal").as_ref())?;
    let rev = query_value(query, "rev").and_then(|rev| rev.as_str().map(String::from));
    Ok((terminal, rev))
}

/// One run as the page reads it: the text, and only the fields that differ from the default.
/// `w`: the grid columns of the run, only when they differ from its code points (wide or
/// zero-width characters).
fn run_json(run: &Run) -> Value {
    let mut out = Map::new();
    out.insert("t".into(), json!(run.text));
    if run.cols != run.text.chars().count() {
        out.insert("w".into(), json!(run.cols));
    }
    let style = run.style;
    for (key, color) in [("fg", style.fg), ("bg", style.bg)] {
        let value = match color {
            RunColor::Default => continue,
            RunColor::Indexed(index) => json!(index),
            RunColor::Rgb(r, g, b) => json!(format!("#{r:02x}{g:02x}{b:02x}")),
        };
        out.insert(key.into(), value);
    }
    let flags = [
        ("b", style.bold),
        ("d", style.dim),
        ("i", style.italic),
        ("u", style.underline),
        ("s", style.strike),
        ("x", style.inverse),
    ];
    for (key, on) in flags {
        if on {
            out.insert(key.into(), json!(true));
        }
    }
    Value::Object(out)
}

/// The answer of a screen read: the rows, or `same` when the page has this `rev`.
pub(super) fn screen_body(terminal: &str, read: &ScreenRows) -> Value {
    let size = json!({ "cols": read.size.cols, "rows": read.size.rows, "alt": read.alt });
    let Some(lines) = &read.lines else {
        return json!({ "terminal": terminal, "rev": read.rev, "same": true, "size": size });
    };
    let lines: Vec<Vec<Value>> = lines
        .iter()
        .map(|line| line.iter().map(run_json).collect())
        .collect();
    json!({
        "terminal": terminal,
        "rev": read.rev,
        "lines": lines,
        "cursor": { "line": read.cursor, "shown": read.cursor_shown },
        "size": size,
    })
}

/// The open shells of a task, by number, each with what runs there. A shell that only waits to
/// come back after a restart has no screen and is left out. May run `ps`.
pub(super) fn terminals(state: &AppState, task: &Task) -> Value {
    let open = state.terminals.list(&task.id);
    let agents = agent_shells(state, &task.id, &open);
    let list: Vec<Value> = open
        .iter()
        .map(|name| {
            // Null where the platform cannot tell (Windows): the page then cuts an input area it
            // finds, since it cannot know that no agent runs (T-0496).
            let program = program_name(state, &task.id, name);
            if !agents.contains(name) {
                return json!({
                    "name": name, "stage": null, "agent": null, "state": null, "group": "idle",
                    "program": program,
                });
            }
            let lane = lane_of(state, task, name);
            // A reply goes to any program that is not a shell (`paste_prompt`), so one that is
            // no agent Natamux knows shows by its own name, not as a plain shell.
            let agent = lane
                .agent
                .or_else(|| program.clone())
                .unwrap_or_else(|| "agent".into());
            json!({
                "name": name,
                "stage": lane.stage,
                "agent": agent,
                "state": lane.state,
                "group": lane.state.map_or("idle", super::routes::group),
                "program": program,
            })
        })
        .collect();
    Value::Array(list)
}

fn program_name(state: &AppState, id: &str, terminal: &str) -> Option<String> {
    let program = state.terminals.foreground(id, terminal)?;
    let base = program.rsplit(['/', '\\']).next().unwrap_or(&program);
    Some(base.to_string())
}

#[cfg(test)]
mod tests {
    use natamux_screen::RunStyle;

    use super::*;
    use crate::terminals::types::Size;

    fn plain(text: &str, cols: usize) -> Run {
        Run {
            text: text.into(),
            style: RunStyle::default(),
            cols,
        }
    }

    #[test]
    fn a_run_sends_only_what_differs_from_the_default() {
        assert_eq!(
            run_json(&plain(": no such file", 14)),
            json!({ "t": ": no such file" })
        );
        let styled = Run {
            text: "error".into(),
            style: RunStyle {
                fg: RunColor::Indexed(1),
                bg: RunColor::Rgb(255, 0, 10),
                bold: true,
                dim: true,
                italic: true,
                underline: true,
                strike: true,
                inverse: true,
            },
            cols: 5,
        };
        assert_eq!(
            run_json(&styled),
            json!({
                "t": "error", "fg": 1, "bg": "#ff000a",
                "b": true, "d": true, "i": true, "u": true, "s": true, "x": true,
            })
        );
    }

    #[test]
    fn a_run_sends_its_columns_only_when_they_differ_from_its_code_points() {
        // A wide character covers 2 columns.
        assert_eq!(
            run_json(&plain("wide 中文 text", 14)),
            json!({ "t": "wide 中文 text", "w": 14 })
        );
        // A Vietnamese letter as a base and 2 combining marks: 3 code points, 1 column.
        assert_eq!(
            run_json(&plain("e\u{323}\u{302}", 1)),
            json!({ "t": "e\u{323}\u{302}", "w": 1 })
        );
        // An emoji with VS16: 2 code points and 2 columns, so no `w`.
        assert_eq!(
            run_json(&plain("👍\u{fe0f}", 2)),
            json!({ "t": "👍\u{fe0f}" })
        );
        assert_eq!(run_json(&plain("tiếng", 5)), json!({ "t": "tiếng" }));
    }

    #[test]
    fn the_same_rev_sends_no_lines() {
        let size = Size { cols: 80, rows: 24 };
        let same = ScreenRows {
            rev: "s1.10.80x24".into(),
            lines: None,
            cursor: Some(3),
            cursor_shown: true,
            size,
            alt: true,
        };
        assert_eq!(
            screen_body("2", &same),
            json!({
                "terminal": "2", "rev": "s1.10.80x24", "same": true,
                "size": { "cols": 80, "rows": 24, "alt": true },
            })
        );
        let mut read = ScreenRows {
            rev: "s1.12.80x24".into(),
            lines: Some(vec![vec![], vec![Run::default()]]),
            cursor: Some(1),
            cursor_shown: true,
            size,
            alt: false,
        };
        assert_eq!(
            screen_body("1", &read),
            json!({
                "terminal": "1", "rev": "s1.12.80x24", "lines": [[], [{ "t": "" }]],
                "cursor": { "line": 1, "shown": true },
                "size": { "cols": 80, "rows": 24, "alt": false },
            })
        );
        read.cursor = None;
        read.cursor_shown = false;
        assert_eq!(
            screen_body("1", &read)["cursor"],
            json!({ "line": null, "shown": false })
        );
    }

    #[test]
    fn a_terminal_name_follows_the_rule_of_the_desktop_routes() {
        assert_eq!(terminal_name(None).ok().as_deref(), Some("1"));
        assert_eq!(
            terminal_name(Some(&json!("12"))).ok().as_deref(),
            Some("12")
        );
        for bad in [
            json!("x!"),
            json!("0"),
            json!(""),
            json!(2),
            json!(["1", "2"]),
        ] {
            assert!(terminal_name(Some(&bad)).is_err(), "{bad}");
        }
        let asked = screen_query("terminal=3&rev=a.1.2x3").ok();
        assert_eq!(asked, Some(("3".into(), Some("a.1.2x3".into()))));
        assert!(screen_query("terminal=1&terminal=2").is_err());
    }

    #[test]
    fn an_old_page_size_and_fit_are_ignored() {
        for old in [
            "cols=44&rows=38&fit=1",
            "cols=44",
            "cols=0&rows=38",
            "cols=x&rows=",
            "cols=44&cols=45&rows=38",
        ] {
            let asked = screen_query(&format!("terminal=2&{old}")).ok();
            assert_eq!(asked, Some(("2".into(), None)), "{old}");
        }
    }
}
