//! The Mod+hover hint over a name (T-0443): the same lookup as Go to Declaration, with no jump,
//! no toast and no history. The text is the declaration's source line, `$x : Type` for a PHP
//! variable, "N declarations" for several, and the name's own line on a declaration. A newer
//! request drops the answer of an older one; an index that is still built gives no hint.

use natamux_proto::workspaces::symbols::SymbolHit;
use natamux_syntax::definitions::signature_line;
use ui::prelude::*;

use super::code_index;
use super::definitions::{Decision, Site, decide, definition_query, find_definitions};
use super::file_editor::FileEditor;
use super::file_types::types_param;
use super::nav_history::NavHistory;
use crate::text_view::code_jump::{Jump, VarJump};

/// `$x : Type` when the type is known, else `$x`.
pub fn var_hint(var: &VarJump) -> String {
    match &var.type_name {
        Some(type_name) => format!("{} : {type_name}", var.name),
        None => var.name.clone(),
    }
}

/// The source line of the declaration `hit`: from the buffer `text` for a hit of this file, else
/// the one the daemon read.
fn hit_line(hit: &SymbolHit, path: &str, text: &str) -> Option<String> {
    let line = if hit.path == path {
        signature_line(text, hit.row)
    } else {
        hit.line.clone().unwrap_or_default()
    };
    (!line.is_empty()).then_some(line)
}

/// The hint of the answers: the one target's line, or the count of several. None: no hint.
pub fn hint_text(hits: &[SymbolHit], path: &str, text: &str) -> Option<String> {
    match decide(hits) {
        Decision::Nothing => None,
        Decision::Jump(index) => hit_line(hits.get(index)?, path, text),
        Decision::Pick => Some(format!("{} declarations", hits.len())),
    }
}

/// Looks up `jump` and gives `show` the hint, or None for no hint. The editor tab and the diff
/// of the Changes tab share it.
pub fn ask_hint<T: 'static>(
    site: Site,
    jump: Jump,
    show: impl Fn(Option<String>, &mut App) + 'static,
    window: &mut Window,
    cx: &mut Context<T>,
) {
    if let Some(var) = &jump.variable {
        show(Some(var_hint(var)), cx);
        return;
    }
    if jump.on_definition {
        show(Some(jump.line.clone()).filter(|line| !line.is_empty()), cx);
        return;
    }
    let local = site.local_hits(&jump);
    // Index off (T-0468): the hint of the buffer's own definitions, and no request.
    let on = code_index::is_on(cx);
    let Some(source) = site.source(cx).filter(|_| on) else {
        show(hint_text(&local, &site.path, &jump.text), cx);
        return;
    };
    let mut query = definition_query(&jump.lookup, &site.path, types_param(cx));
    query.with_line = true;
    let text = jump.text.clone();
    let request = NavHistory::next_hint(cx);
    cx.spawn_in(window, async move |_, cx| {
        let state = source.symbol_state(&site.task).await.ok();
        if !state.is_some_and(|state| state.state == "ready") {
            return;
        }
        let found = find_definitions(&source, &site, query, local).await;
        let hint = hint_text(&found.hits, &site.path, &text);
        cx.update(|_, cx| {
            if NavHistory::is_newest_hint(cx, request) {
                show(hint, cx);
            }
        })
        .ok();
    })
    .detach();
}

impl FileEditor {
    /// Mod held and the pointer rested on the word at byte `at`: the hint of its lookup.
    pub fn hover_lookup(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.body.as_ref().map(|body| body.read(cx).view().clone()) else {
            return;
        };
        let Some(jump) = view.jump_at(Some(at), cx) else {
            return;
        };
        let show = move |text: Option<String>, cx: &mut App| view.set_hint(at, text, cx);
        ask_hint(self.site(cx), jump, show, window, cx);
    }
}

#[cfg(test)]
#[path = "definition_hints_tests.rs"]
mod tests;
