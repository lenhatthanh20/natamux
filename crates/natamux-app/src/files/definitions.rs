//! Go to Definition, Go to symbol in workspace, Go Back and Go Forward of the editor tab
//! (T-0434). The buffer's own outline answers first (unsaved edits count), then the daemon's
//! index for the other files. One answer jumps; several open the picker; none says so in a toast.
//! Every jump keeps the place it left (`nav_history.rs`). A jump opens the file through the
//! dashboard, as Open in editor does, so the same path serves this file and the others.

use gpui::Entity;
use natamux_client::ClientError;
use natamux_proto::workspaces::files::EntryKind;
use natamux_proto::workspaces::symbols::{DefinitionQuery, SymbolHit, SymbolList};
use natamux_syntax::definitions::Definition;
use natamux_syntax::lookup::Lookup;
use ui::prelude::*;

use super::file_editor::FileEditor;
use super::file_types::types_param;
use super::nav_history::{NavHistory, Place};
use super::symbol_picker::{open_definitions, open_workspace_symbols};
use crate::app::dashboard::Dashboard;
use crate::app::source::{Source, reason};
use crate::components::toast_rules::ToastTone;
use crate::git::change_rules::split_path;
use crate::text_view::code_jump::Jump;

pub const WAITING: &str = "Indexing the project, the jump follows when it is done.";

/// What the answers lead to.
#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    Nothing,
    Jump(usize),
    Pick,
}

/// One hit, or exactly one `exact` hit, jumps at once; more open the picker.
pub fn decide(hits: &[SymbolHit]) -> Decision {
    match hits {
        [] => Decision::Nothing,
        [_] => Decision::Jump(0),
        many => {
            let mut exact = many.iter().enumerate().filter(|(_, hit)| hit.exact);
            match (exact.next(), exact.next()) {
                (Some((index, _)), None) => Decision::Jump(index),
                _ => Decision::Pick,
            }
        }
    }
}

/// The daemon's question for a lookup of the file `from`.
pub fn definition_query(lookup: &Lookup, from: &str, types: String) -> DefinitionQuery {
    let call = lookup.call.as_ref();
    DefinitionQuery {
        name: lookup.name.clone(),
        want: lookup.want.as_str().to_owned(),
        class: lookup.class.clone(),
        self_class: lookup.self_class.clone(),
        call_class: call.and_then(|(class, _)| class.clone()),
        call_name: call.map(|(_, name)| name.clone()),
        from: from.to_owned(),
        types,
    }
}

/// A definition of this buffer as a hit of this file.
pub fn local_hit(def: &Definition, path: &str) -> SymbolHit {
    SymbolHit {
        path: path.to_owned(),
        row: def.row,
        column: def.column,
        text: def.text.clone(),
        kind: def.kind.as_str().to_owned(),
        container: def.container.clone(),
        exact: false,
    }
}

/// Local hits first, then the daemon's, minus its hits in this file (the buffer is newer).
pub fn merge(local: Vec<SymbolHit>, daemon: Vec<SymbolHit>, path: &str) -> Vec<SymbolHit> {
    let others = daemon.into_iter().filter(|hit| hit.path != path);
    local.into_iter().chain(others).collect()
}

/// What a jump needs: the dashboard to open the file, and the place the jump leaves.
#[derive(Clone)]
struct Jumper {
    dashboard: Entity<Dashboard>,
    task: String,
    from: Place,
}

impl Jumper {
    fn toast(&self, text: &str, tone: ToastTone, cx: &mut App) {
        self.dashboard
            .update(cx, |dashboard, cx| dashboard.toast(text, tone, None, cx));
    }

    fn open(&self, place: &Place, cx: &mut App) {
        let (task, at) = (self.task.clone(), (place.row + 1, Some(place.column + 1)));
        self.dashboard.update(cx, |dashboard, cx| {
            dashboard.open_file_at(&task, &place.path, at, cx)
        });
    }

    /// Goes to `hit`; Go Back returns to where the jump started.
    fn jump(&self, hit: &SymbolHit, cx: &mut App) {
        NavHistory::stacks(cx, &self.task).jumped(self.from.clone());
        let place = Place {
            path: hit.path.clone(),
            row: hit.row,
            column: hit.column,
        };
        self.open(&place, cx);
    }

    /// The answers are in: jump, pick or say there is none.
    fn answered(
        &self,
        name: &str,
        on_definition: bool,
        hits: Vec<SymbolHit>,
        window: &mut Window,
        cx: &mut App,
    ) {
        match decide(&hits) {
            Decision::Jump(index) => {
                if let Some(hit) = hits.get(index) {
                    self.jump(hit, cx);
                }
            }
            Decision::Pick => {
                let jumper = self.clone();
                open_definitions(hits, move |hit, _, cx| jumper.jump(&hit, cx), window, cx);
            }
            Decision::Nothing if on_definition => self.toast(
                &format!("This is the definition of `{name}`."),
                ToastTone::Info,
                cx,
            ),
            Decision::Nothing => self.toast(
                &format!("No definition found for `{name}`."),
                ToastTone::Info,
                cx,
            ),
        }
    }
}

/// Asks for the definitions of `jump`, a lookup in file `path`, and goes to the answer: the
/// editor tab and the diff of the Changes tab share it.
pub fn ask_definition<T: 'static>(
    dashboard: &Entity<Dashboard>,
    task: &str,
    path: &str,
    from: Place,
    jump: Jump,
    window: &mut Window,
    cx: &mut Context<T>,
) {
    let Some(source) = dashboard.read(cx).source().cloned() else {
        return;
    };
    let jumper = Jumper {
        dashboard: dashboard.clone(),
        task: task.to_owned(),
        from,
    };
    let local: Vec<SymbolHit> = (jump.local.iter())
        .map(|def| local_hit(def, path))
        .collect();
    let query = definition_query(&jump.lookup, path, types_param(cx));
    let (name, on_definition) = (jump.lookup.name, jump.on_definition);
    let request = NavHistory::next_request(cx);
    cx.spawn_in(window, async move |_, cx| {
        // The daemon holds the request while the worktree is indexed; the footer shows how
        // far it is, so the toast comes once.
        let state = source.symbol_state(&jumper.task).await.ok();
        if state.is_some_and(|state| state.state != "ready") {
            cx.update(|_, cx| jumper.toast(WAITING, ToastTone::Info, cx))
                .ok();
        }
        let answer = source.definitions(&jumper.task, query).await;
        cx.update(|window, cx| {
            if !NavHistory::is_newest(cx, request) {
                return;
            }
            let failed = answer.as_ref().err().map(reason);
            let SymbolList { hits, .. } = answer.unwrap_or_default();
            let hits = merge(local, hits, &jumper.from.path);
            match failed.filter(|_| hits.is_empty()) {
                Some(message) => jumper.toast(&message, ToastTone::Error, cx),
                None => jumper.answered(&name, on_definition, hits, window, cx),
            }
        })
        .ok();
    })
    .detach();
}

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
    /// The caret as a place of this file.
    fn place(&self, cx: &App) -> Place {
        let (row, column) = self
            .body
            .as_ref()
            .map_or((0, 0), |body| body.read(cx).view().caret_place(cx));
        Place {
            path: self.path.clone(),
            row,
            column,
        }
    }

    fn jumper(&self, cx: &App) -> Jumper {
        Jumper {
            dashboard: self.dashboard.clone(),
            task: self.task_id.clone(),
            from: self.place(cx),
        }
    }

    /// F12, Mod+click and the right-click item. `at` is the clicked byte; None: the caret.
    pub fn go_to_definition(
        &mut self,
        at: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_rendered(false, window, cx);
        let Some(body) = self.body.clone() else {
            return;
        };
        let Some(jump) = body.read(cx).view().jump_at(at, cx) else {
            return;
        };
        let from = self.place(cx);
        let dashboard = self.dashboard.clone();
        let (task, path) = (self.task_id.clone(), self.path.clone());
        ask_definition(&dashboard, &task, &path, from, jump, window, cx);
    }

    /// Mod+T: the symbols of the whole worktree.
    pub fn workspace_symbols(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_rendered(false, window, cx);
        let jumper = self.jumper(cx);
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
        let jumper = self.jumper(cx);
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

#[cfg(test)]
#[path = "definitions_tests.rs"]
mod tests;
