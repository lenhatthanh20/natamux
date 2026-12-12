//! Mod+T, Go Back and Go Forward of the editor tab (T-0434): the symbols of the whole worktree,
//! and the walk through the places the jumps left (`nav_history.rs`).

use natamux_client::ClientError;
use natamux_proto::workspaces::files::EntryKind;
use ui::prelude::*;

use super::file_editor::FileEditor;
use super::nav_history::NavHistory;
use super::symbol_picker::open_workspace_symbols;
use crate::app::source::Source;
use crate::git::change_rules::split_path;

/// Whether the file is still in the worktree: its folder lists it. Any answer but a 404 keeps
/// the place, so a hiccup does not eat the history.
async fn file_exists(source: &Source, task: &str, path: &str) -> bool {
    let (folder, name) = split_path(path);
    match source.list_folder(task, folder.trim_end_matches('/')).await {
        Ok(entries) => entries
            .iter()
            .any(|entry| entry.name == name && entry.kind == EntryKind::File),
        Err(ClientError::Status { status: 404, .. }) => false,
        Err(_) => true,
    }
}

impl FileEditor {
    /// Mod+T: the symbols of the whole worktree.
    pub fn workspace_symbols(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_rendered(false, window, cx);
        let jumper = self.site(cx).jumper();
        open_workspace_symbols(
            &self.dashboard,
            &self.task_id,
            move |hit, _, cx| jumper.jump(&hit, cx),
            window,
            cx,
        );
    }

    pub fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.walk(false, window, cx);
    }

    pub fn go_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.walk(true, window, cx);
    }

    /// Back or forward to the next place whose file still exists; this place goes on the other
    /// stack.
    fn walk(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(source) = self.dashboard.read(cx).source().cloned() else {
            return;
        };
        let jumper = self.site(cx).jumper();
        cx.spawn_in(window, async move |_, cx| {
            loop {
                let task = jumper.task.clone();
                let popped = cx
                    .update(|_, cx| {
                        let stacks = NavHistory::stacks(cx, &task);
                        if forward {
                            stacks.pop_forward()
                        } else {
                            stacks.pop_back()
                        }
                    })
                    .ok()
                    .flatten();
                let Some(place) = popped else {
                    return;
                };
                if !file_exists(&source, &task, &place.path).await {
                    continue;
                }
                cx.update(|_, cx| {
                    let stacks = NavHistory::stacks(cx, &task);
                    let left = jumper.from.clone();
                    if forward {
                        stacks.keep_back(left);
                    } else {
                        stacks.keep_forward(left);
                    }
                    jumper.open(&place, cx);
                })
                .ok();
                return;
            }
        })
        .detach();
    }
}
