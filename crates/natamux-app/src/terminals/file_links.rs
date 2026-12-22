//! The file paths in a terminal's output, with the Cmd key held (Ctrl elsewhere): a path is a
//! link when the task's file list has it, the list Go to File keeps, and a click opens it in the
//! app's own editor. So only files of the worktree open, and nothing goes to the system
//! (docs/plan-mit-license.md, D5).

use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, Entity, WeakEntity};

use super::remote_terminal::RemoteTerminal;
use super::term::links::FileAsk;
use crate::app::dashboard::Dashboard;

/// Links the paths in `terminal` to the files of its task. Once per terminal: a pane calls this
/// each time it draws.
pub fn connect_files(
    terminal: &Entity<RemoteTerminal>,
    dashboard: &Entity<Dashboard>,
    cx: &mut App,
) {
    if terminal.read(cx).on_file_ask().is_some() {
        return;
    }
    let task = terminal.read(cx).task_id().to_owned();
    let (weak, dashboard) = (terminal.downgrade(), dashboard.downgrade());
    let run = Rc::new(move |ask: FileAsk, cx: &mut App| {
        let Some(dashboard) = dashboard.upgrade() else {
            return;
        };
        match ask {
            FileAsk::List => give_files(&task, &weak, &dashboard, cx),
            FileAsk::Open(file) => dashboard.update(cx, |dashboard, cx| match file.line {
                Some(line) => dashboard.open_file_at(&task, &file.path, line, cx),
                None => dashboard.open_file(&task, &file.path, cx),
            }),
        }
    });
    terminal.update(cx, |terminal, _| terminal.set_on_file_ask(run));
}

/// Gives the terminal the kept file list of its task, else reads it and keeps it for Go to File
/// too. A read that fails leaves the paths plain text.
fn give_files(
    task: &str,
    terminal: &WeakEntity<RemoteTerminal>,
    dashboard: &Entity<Dashboard>,
    cx: &mut App,
) {
    let kept = dashboard.read(cx).files.file_list(task);
    if let Some(files) = kept {
        terminal
            .update(cx, |terminal, cx| terminal.set_files(files, cx))
            .ok();
        return;
    }
    let Some(source) = dashboard.read(cx).source().cloned() else {
        return;
    };
    let answer = source.list_files(task);
    let mark = dashboard.read(cx).files.list_mark();
    let (task, terminal, dashboard) = (task.to_owned(), terminal.clone(), dashboard.clone());
    cx.spawn(async move |cx| {
        let Ok(list) = answer.await else {
            return;
        };
        let files = Arc::new(list.files);
        let kept = Arc::clone(&files);
        dashboard.update(cx, |dashboard, _| {
            dashboard.files.keep_file_list(&task, kept, mark)
        });
        terminal
            .update(cx, |terminal, cx| terminal.set_files(files, cx))
            .ok();
    })
    .detach();
}

#[cfg(test)]
#[path = "file_links_tests.rs"]
mod tests;
