//! Go to Declaration or Usages (T-0434, T-0443). The decision: a PHP variable is answered from the
//! buffer; the name of a definition shows its usages; any other name goes to its definitions
//! (the buffer's own outline first, unsaved edits count, then the daemon's index). One answer or
//! exactly one `exact` answer jumps; several open Choose Declaration; none says so in a toast.
//! Show Usages asks for the definitions first and lists the usages of the one it finds. Every
//! jump keeps the place it left (`nav_history.rs`) and opens the file through the dashboard.

use gpui::Entity;
use natamux_proto::workspaces::symbols::{DefinitionQuery, SymbolHit, SymbolList};
use natamux_syntax::definitions::Definition;
use natamux_syntax::lookup::Lookup;
use ui::prelude::*;

use super::code_index;
use super::file_editor::FileEditor;
use super::file_types::types_param;
use super::jumper::Jumper;
use super::nav_history::{NavHistory, Place};
use super::usages::{
    Ask, UsageTarget, ask_usages, run_usages, target_of_definition, target_of_hit,
    target_of_lookup, variable_flow,
};
use super::usages_popup::open_declarations;
use super::usages_rows::decl_row;
use crate::app::dashboard::Dashboard;
use crate::app::source::{Source, reason};
use crate::components::toast_rules::ToastTone;
use crate::text_view::code_jump::{Jump, NameAnchor};

/// Choose Declaration shows this many rows at most, as the daemon's cap is.
const MAX_DECLARATIONS: usize = 50;

/// What the answers lead to.
#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    Nothing,
    Jump(usize),
    Pick,
}

/// One hit, or exactly one `exact` hit, jumps at once; more open Choose Declaration.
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

/// What Mod+click and F12 do first.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    /// A PHP variable: answered from the buffer, no request.
    Variable,
    /// On the name of a definition: its usages.
    Usages,
    /// Else: the definitions.
    Definitions,
}

pub fn action_for(variable: bool, on_definition: bool) -> Action {
    match (variable, on_definition) {
        (true, _) => Action::Variable,
        (false, true) => Action::Usages,
        (false, false) => Action::Definitions,
    }
}

/// The daemon's question for a lookup of the file `from`.
pub fn definition_query(lookup: &Lookup, from: &str, types: String) -> DefinitionQuery {
    let call = lookup.call.as_ref();
    let prop = lookup.prop.as_ref();
    DefinitionQuery {
        name: lookup.name.clone(),
        want: lookup.want.as_str().to_owned(),
        class: lookup.class.clone(),
        self_class: lookup.self_class.clone(),
        call_class: call.and_then(|(class, _)| class.clone()),
        call_name: call.map(|(_, name)| name.clone()),
        from: from.to_owned(),
        types,
        prop_class: prop.map(|(class, _)| class.clone()),
        prop_name: prop.map(|(_, name)| name.clone()),
        with_line: false,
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
        line: None,
    }
}

/// Local hits first, then the daemon's, minus its hits in this file (the buffer is newer).
pub fn merge(local: Vec<SymbolHit>, daemon: Vec<SymbolHit>, path: &str) -> Vec<SymbolHit> {
    let others = daemon.into_iter().filter(|hit| hit.path != path);
    local.into_iter().chain(others).collect()
}

/// Keeps `MAX_DECLARATIONS` hits; the answer counts as cut when it was or when hits went.
pub fn cap(hits: &mut Vec<SymbolHit>, cut: bool) -> bool {
    let over = hits.len() > MAX_DECLARATIONS;
    hits.truncate(MAX_DECLARATIONS);
    cut || over
}

/// The usages to list after a Show Usages on a usage: those of the one declaration the answers
/// lead to, else by name and kind alone.
pub fn target_after(lookup: &Lookup, hits: &[SymbolHit]) -> UsageTarget {
    let declaration = match decide(hits) {
        Decision::Jump(index) => hits.get(index),
        _ => None,
    };
    match declaration {
        Some(hit) => target_of_hit(lookup, hit),
        None => target_of_lookup(lookup, hits),
    }
}

/// Where a request came from: the file it is asked in and the caret's place there.
pub struct Site {
    pub dashboard: Entity<Dashboard>,
    pub task: String,
    pub path: String,
    pub from: Place,
}

impl Site {
    pub fn jumper(&self) -> Jumper {
        Jumper {
            dashboard: self.dashboard.clone(),
            task: self.task.clone(),
            from: self.from.clone(),
        }
    }

    /// The name the request is about, as the Current tag marks it.
    fn current(&self, jump: &Jump) -> Place {
        Place {
            path: self.path.clone(),
            row: jump.place.0,
            column: jump.place.1,
        }
    }

    pub fn source(&self, cx: &App) -> Option<std::sync::Arc<Source>> {
        self.dashboard.read(cx).source().cloned()
    }

    /// The hits of the buffer for `jump`.
    pub fn local_hits(&self, jump: &Jump) -> Vec<SymbolHit> {
        let defs = jump.local.iter();
        defs.map(|def| local_hit(def, &self.path)).collect()
    }
}

/// The definitions of the buffer and of the daemon for one lookup.
pub struct Found {
    pub hits: Vec<SymbolHit>,
    /// The daemon cut its answer.
    pub cut: bool,
    /// Why the daemon failed.
    pub failed: Option<String>,
}

impl Found {
    /// The reason to tell, when the daemon failed and there is no hit to go to anyway.
    pub fn failure(&self) -> Option<&String> {
        self.failed.as_ref().filter(|_| self.hits.is_empty())
    }
}

pub async fn find_definitions(
    source: &Source,
    site: &Site,
    query: DefinitionQuery,
    local: Vec<SymbolHit>,
) -> Found {
    let answer = source.definitions(&site.task, query).await;
    let failed = answer.as_ref().err().map(reason);
    let SymbolList { hits, truncated } = answer.unwrap_or_default();
    Found {
        hits: merge(local, hits, &site.path),
        cut: truncated,
        failed,
    }
}

/// F12, Mod+click and the right-click row: the decision of part 1. The editor tab and the diff
/// of the Changes tab share it.
pub fn go_to_declaration<T: 'static>(
    site: Site,
    jump: Jump,
    window: &mut Window,
    cx: &mut Context<T>,
) {
    match action_for(jump.variable.is_some(), jump.on_definition) {
        Action::Variable => {
            let anchor = jump.anchor;
            if let Some(var) = jump.variable {
                variable_flow(&site.jumper(), var, false, anchor, window, cx);
            }
        }
        Action::Usages => ask_own_usages(site, jump, window, cx),
        Action::Definitions => ask_definition(site, jump, window, cx),
    }
}

/// Show Usages (Shift+F12 and the right-click row).
pub fn show_usages<T: 'static>(site: Site, jump: Jump, window: &mut Window, cx: &mut Context<T>) {
    match action_for(jump.variable.is_some(), jump.on_definition) {
        Action::Variable => {
            let anchor = jump.anchor;
            if let Some(var) = jump.variable {
                variable_flow(&site.jumper(), var, true, anchor, window, cx);
            }
        }
        Action::Usages => ask_own_usages(site, jump, window, cx),
        Action::Definitions => ask_usages_of_usage(site, jump, window, cx),
    }
}

/// The usages of the definition the place is on.
fn ask_own_usages<T: 'static>(site: Site, jump: Jump, window: &mut Window, cx: &mut Context<T>) {
    let target = match &jump.own {
        Some(own) => target_of_definition(own, &jump.lookup, &site.path),
        None => target_of_lookup(&jump.lookup, &[]),
    };
    let ask = Ask {
        jumper: site.jumper(),
        target,
        anchor: jump.anchor,
        current: Some(site.current(&jump)),
        types: types_param(cx),
    };
    ask_usages(ask, window, cx);
}

/// Asks for the definitions of `jump` and goes to the answer.
pub fn ask_definition<T: 'static>(
    site: Site,
    jump: Jump,
    window: &mut Window,
    cx: &mut Context<T>,
) {
    let Some(source) = site.source(cx) else {
        return;
    };
    let local = site.local_hits(&jump);
    let query = definition_query(&jump.lookup, &site.path, types_param(cx));
    let (name, anchor) = (jump.lookup.name, jump.anchor);
    let on = code_index::is_on(cx);
    let request = NavHistory::next_request(cx);
    cx.spawn_in(window, async move |_, cx| {
        let jumper = site.jumper();
        // Off (T-0468): the definitions of the buffer only, and no request.
        let found = if on {
            jumper.say_if_indexing(&source, cx).await;
            find_definitions(&source, &site, query, local).await
        } else {
            Found {
                hits: local,
                cut: false,
                failed: None,
            }
        };
        cx.update(|window, cx| {
            if !NavHistory::is_newest(cx, request) {
                return;
            }
            match found.failure() {
                Some(message) => jumper.toast(message, ToastTone::Error, cx),
                None if !on && found.hits.is_empty() => {
                    jumper.toast(code_index::OFF, ToastTone::Info, cx)
                }
                None => answered(&jumper, &name, found, anchor, window, cx),
            }
        })
        .ok();
    })
    .detach();
}

/// The answers are in: jump, choose or say there is none.
fn answered(
    jumper: &Jumper,
    name: &str,
    found: Found,
    anchor: Option<NameAnchor>,
    window: &mut Window,
    cx: &mut App,
) {
    let Found { mut hits, cut, .. } = found;
    match decide(&hits) {
        Decision::Jump(index) => {
            if let Some(hit) = hits.get(index) {
                jumper.jump(hit, cx);
            }
        }
        Decision::Pick => {
            let cut = cap(&mut hits, cut);
            let rows = hits.into_iter().map(|hit| decl_row(name, hit)).collect();
            let jumper = jumper.clone();
            let on_pick = std::rc::Rc::new(move |place: Place, _: &mut Window, cx: &mut App| {
                jumper.jump_to(&place, cx)
            });
            open_declarations(rows, cut, on_pick, anchor, window, cx);
        }
        Decision::Nothing => {
            let text = format!("No definition found for `{name}`.");
            jumper.toast(&text, ToastTone::Info, cx);
        }
    }
}

/// Show Usages on a usage: the definitions first, then the usages of the one it leads to.
fn ask_usages_of_usage<T: 'static>(
    site: Site,
    jump: Jump,
    window: &mut Window,
    cx: &mut Context<T>,
) {
    if !code_index::is_on(cx) {
        site.jumper().toast(code_index::OFF, ToastTone::Info, cx);
        return;
    }
    let Some(source) = site.source(cx) else {
        return;
    };
    let local = site.local_hits(&jump);
    let query = definition_query(&jump.lookup, &site.path, types_param(cx));
    let (lookup, anchor) = (jump.lookup, jump.anchor);
    let current = Place {
        path: site.path.clone(),
        row: jump.place.0,
        column: jump.place.1,
    };
    let types = types_param(cx);
    let request = NavHistory::next_request(cx);
    cx.spawn_in(window, async move |_, cx| {
        let jumper = site.jumper();
        jumper.say_if_indexing(&source, cx).await;
        let found = find_definitions(&source, &site, query, local).await;
        let newest = cx.update(|_, cx| NavHistory::is_newest(cx, request));
        if !newest.unwrap_or(false) {
            return;
        }
        if let Some(message) = found.failure() {
            cx.update(|_, cx| jumper.toast(message, ToastTone::Error, cx))
                .ok();
            return;
        }
        let target = target_after(&lookup, &found.hits);
        let ask = Ask {
            jumper,
            target,
            anchor,
            current: Some(current),
            types,
        };
        run_usages(ask, source, request, cx).await;
    })
    .detach();
}

impl FileEditor {
    /// The caret as a place of this file.
    pub(super) fn place(&self, cx: &App) -> Place {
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

    pub(super) fn site(&self, cx: &App) -> Site {
        Site {
            dashboard: self.dashboard.clone(),
            task: self.task_id.clone(),
            path: self.path.clone(),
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
        go_to_declaration(self.site(cx), jump, window, cx);
    }

    /// Shift+F12 and the right-click row Show Usages.
    pub fn show_usages(&mut self, at: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.set_rendered(false, window, cx);
        let Some(body) = self.body.clone() else {
            return;
        };
        let Some(jump) = body.read(cx).view().jump_at(at, cx) else {
            return;
        };
        show_usages(self.site(cx), jump, window, cx);
    }
}

#[cfg(test)]
#[path = "definitions_tests.rs"]
mod tests;
