//! Show usages (T-0443): what the usages are of, the daemon's pages, and the popup that shows
//! them. The first page waits 300 ms; a slower search opens the popup with "Searching…" first.
//! A newer request drops the answer of an older one (`NavHistory::next_request`). A PHP variable
//! is answered from the buffer alone, with no request.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use futures::future::{Either, select};
use gpui::{AsyncWindowContext, Context, Entity};
use natamux_proto::workspaces::symbols::{SymbolHit, UsageQuery};
use natamux_syntax::definitions::Definition;
use natamux_syntax::lookup::{Lookup, Want};
use ui::prelude::*;

use super::code_index;
use super::jumper::Jumper;
use super::nav_history::{NavHistory, Place};
use super::usages_popup::{Fetch, Head, Hooks, PageFuture, Shown, UsagesPopup, open_usages};
use super::usages_rows::{
    OUT_OF_TIME, Page, UsageRow, folder_text, header_name, kind_label, page_of,
};
use crate::app::source::{Source, reason};
use crate::components::toast_rules::ToastTone;
use crate::text_view::code_jump::{NameAnchor, VarJump, VarRow};

/// How long the first page may take before the popup opens with "Searching…".
const SLOW: Duration = Duration::from_millis(300);

/// What the usages are of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsageTarget {
    pub name: String,
    /// `class`, `function`, `method`, `const`, `property` or `other`.
    pub kind: String,
    /// The full name of the class that declares it, or of the class itself.
    pub class: Option<String>,
    /// Where it is declared: that name is never a usage. None: not known.
    pub declaration: Option<Place>,
}

/// Everything a usages request needs.
pub struct Ask {
    pub jumper: Jumper,
    pub target: UsageTarget,
    pub anchor: Option<NameAnchor>,
    /// The place the command came from: its row has the Current tag.
    pub current: Option<Place>,
    pub types: String,
}

/// The daemon's kinds: an index kind as is, a file or anything else as `other`.
fn query_kind(kind: &str) -> String {
    match kind {
        "class" | "function" | "method" | "const" | "property" => kind.to_owned(),
        _ => "other".to_owned(),
    }
}

/// The usages of the definition `own` of the buffer at `path`.
pub fn target_of_definition(own: &Definition, lookup: &Lookup, path: &str) -> UsageTarget {
    let kind = own.kind.as_str();
    let class = match kind {
        "class" => lookup.class.clone(),
        "method" | "property" | "const" => {
            lookup.self_class.clone().or_else(|| own.container.clone())
        }
        _ => None,
    };
    UsageTarget {
        name: own.name.clone(),
        kind: query_kind(kind),
        class,
        declaration: Some(Place {
            path: path.to_owned(),
            row: own.row,
            column: own.column,
        }),
    }
}

/// The usages of the declaration `hit` that the lookup led to.
pub fn target_of_hit(lookup: &Lookup, hit: &SymbolHit) -> UsageTarget {
    let class = match hit.kind.as_str() {
        "class" => lookup.class.clone(),
        "method" | "property" | "const" => hit.container.clone(),
        _ => None,
    };
    UsageTarget {
        name: lookup.name.clone(),
        kind: query_kind(&hit.kind),
        class,
        declaration: Some(Place {
            path: hit.path.clone(),
            row: hit.row,
            column: hit.column,
        }),
    }
}

/// The usages by name and kind alone, when no one declaration is known. The kind is the one all
/// `hits` have, else the one the syntax wanted.
pub fn target_of_lookup(lookup: &Lookup, hits: &[SymbolHit]) -> UsageTarget {
    let first = hits.first().map(|hit| hit.kind.as_str());
    let same = first.filter(|kind| hits.iter().all(|hit| hit.kind == *kind));
    let kind = match (same, lookup.want) {
        (Some(kind), _) => query_kind(kind),
        (None, Want::Class) => "class".to_owned(),
        (None, Want::Function) => "function".to_owned(),
        (None, Want::Method | Want::Callable) => "method".to_owned(),
        (None, Want::Const) => "const".to_owned(),
        (None, Want::Property) => "property".to_owned(),
        (None, _) => "other".to_owned(),
    };
    UsageTarget {
        name: lookup.name.clone(),
        kind,
        class: None,
        declaration: None,
    }
}

pub fn usage_query(target: &UsageTarget, after: String, types: String) -> UsageQuery {
    let at = target.declaration.as_ref();
    UsageQuery {
        name: target.name.clone(),
        kind: target.kind.clone(),
        class: target.class.clone(),
        path: at.map(|place| place.path.clone()).unwrap_or_default(),
        row: at.map_or(0, |place| place.row),
        column: at.map_or(0, |place| place.column),
        after,
        types,
    }
}

/// The popup's header: the kind and name in bold, the declaration's folder muted.
pub fn head_of(target: &UsageTarget) -> Head {
    let name = header_name(&target.kind, &target.name, target.class.as_deref());
    Head {
        bold: format!("{} {name}", kind_label(&target.kind, false)),
        muted: target
            .declaration
            .as_ref()
            .map(|place| folder_text(&place.path))
            .unwrap_or_default(),
    }
}

pub fn no_usages_text(name: &str, timed_out: bool) -> String {
    if timed_out {
        OUT_OF_TIME.to_owned()
    } else {
        format!("No usages found for `{name}`.")
    }
}

/// The popup's calls back: a pick jumps, a failed page says why, the next page comes from
/// `fetch`.
pub fn popup_hooks(jumper: &Jumper, fetch: Option<Fetch>) -> Hooks {
    let (pick, errors) = (jumper.clone(), jumper.clone());
    Hooks {
        on_pick: Rc::new(move |place, _, cx| pick.jump_to(&place, cx)),
        on_error: Rc::new(move |message, cx| errors.toast(&message, ToastTone::Error, cx)),
        fetch,
    }
}

/// Asks the daemon for the page after `after`.
fn fetcher(source: &Arc<Source>, ask: &Ask) -> Fetch {
    let source = source.clone();
    let task = ask.jumper.task.clone();
    let (target, types, current) = (ask.target.clone(), ask.types.clone(), ask.current.clone());
    Rc::new(move |after| -> PageFuture {
        let answer = source.usages(&task, usage_query(&target, after, types.clone()));
        let current = current.clone();
        Box::pin(async move {
            let list = answer.await.map_err(|error| reason(&error))?;
            Ok(page_of(list, current.as_ref()))
        })
    })
}

/// Asks for the usages and shows them; the editor tab and the diff share it.
pub fn ask_usages<T: 'static>(ask: Ask, window: &mut Window, cx: &mut Context<T>) {
    if !code_index::is_on(cx) {
        ask.jumper.toast(code_index::OFF, ToastTone::Info, cx);
        return;
    }
    let Some(source) = ask.jumper.dashboard.read(cx).source().cloned() else {
        return;
    };
    let request = NavHistory::next_request(cx);
    cx.spawn_in(window, async move |_, cx| {
        run_usages(ask, source, request, cx).await
    })
    .detach();
}

/// The request itself, for a caller that already runs in a task of its own.
pub async fn run_usages(ask: Ask, source: Arc<Source>, request: u64, cx: &mut AsyncWindowContext) {
    ask.jumper.say_if_indexing(&source, cx).await;
    let fetch = fetcher(&source, &ask);
    let timer = Box::pin(cx.background_executor().timer(SLOW));
    let (answer, popup) = match select(fetch(String::new()), timer).await {
        Either::Left((answer, _)) => (answer, None),
        Either::Right((_, pending)) => {
            let opened = cx.update(|window, cx| open_searching(&ask, &fetch, request, window, cx));
            (pending.await, opened.ok().flatten())
        }
    };
    cx.update(|window, cx| finish(&ask, fetch, request, answer, popup, window, cx))
        .ok();
}

/// The popup with the header, the spinner and "Searching…": the search is slow.
fn open_searching(
    ask: &Ask,
    fetch: &Fetch,
    request: u64,
    window: &mut Window,
    cx: &mut App,
) -> Option<Entity<UsagesPopup>> {
    if !NavHistory::is_newest(cx, request) {
        return None;
    }
    let shown = Shown {
        head: head_of(&ask.target),
        rows: Vec::new(),
        next: None,
        timed_out: false,
        loading: true,
    };
    let hooks = popup_hooks(&ask.jumper, Some(fetch.clone()));
    Some(open_usages(shown, hooks, ask.anchor, window, cx))
}

fn close_popup(popup: &Option<Entity<UsagesPopup>>, cx: &mut App) {
    if let Some(popup) = popup {
        popup.update(cx, |popup, cx| popup.close(cx));
    }
}

/// The first page is in: 0 usages say so, one jumps, more show.
fn finish(
    ask: &Ask,
    fetch: Fetch,
    request: u64,
    answer: Result<Page, String>,
    popup: Option<Entity<UsagesPopup>>,
    window: &mut Window,
    cx: &mut App,
) {
    if !NavHistory::is_newest(cx, request) {
        close_popup(&popup, cx);
        return;
    }
    let page = match answer {
        Ok(page) if !page.rows.is_empty() => page,
        Ok(page) => {
            close_popup(&popup, cx);
            let text = no_usages_text(&ask.target.name, page.timed_out);
            return ask.jumper.toast(&text, ToastTone::Info, cx);
        }
        Err(message) => {
            close_popup(&popup, cx);
            return ask.jumper.toast(&message, ToastTone::Error, cx);
        }
    };
    let only = page
        .rows
        .first()
        .filter(|_| page.rows.len() == 1 && page.next.is_none());
    match (&popup, only.map(|row| row.place.clone())) {
        (None, Some(place)) => ask.jumper.jump_to(&place, cx),
        (None, None) => {
            let shown = Shown {
                head: head_of(&ask.target),
                rows: page.rows,
                next: page.next,
                timed_out: page.timed_out,
                loading: false,
            };
            let hooks = popup_hooks(&ask.jumper, Some(fetch));
            open_usages(shown, hooks, ask.anchor, window, cx);
        }
        (Some(popup), _) => popup.update(cx, |popup, cx| popup.fill(page, cx)),
    }
}

/// What a PHP variable leads to.
#[derive(Debug, PartialEq, Eq)]
pub enum VarPlan {
    /// The caret goes to the declaration (row, column).
    Declaration(u32, u32),
    NoDeclaration,
    NoUsages,
    /// The one row, which is not the place the command came from, is the place to go to.
    Row,
    Popup,
}

/// Mod+click goes to the declaration, and on the declaration lists the occurrences; Show Usages
/// (`usages`) lists them everywhere. One other row is gone to at once.
pub fn variable_plan(var: &VarJump, usages: bool) -> VarPlan {
    if !usages && !var.on_declaration {
        return match var.declaration {
            Some((row, column)) => VarPlan::Declaration(row, column),
            None => VarPlan::NoDeclaration,
        };
    }
    match var.rows.iter().filter(|row| !row.current).count() {
        0 => VarPlan::NoUsages,
        1 => VarPlan::Row,
        _ => VarPlan::Popup,
    }
}

/// The occurrences of a variable of the file `path` as rows of the popup.
pub fn variable_rows(var: &VarJump, path: &str) -> Vec<UsageRow> {
    let place = |row: u32, column: u32| Place {
        path: path.to_owned(),
        row,
        column,
    };
    let row_of = |row: &VarRow| UsageRow {
        place: place(row.row, row.column),
        line_text: row.line_text.clone(),
        range: row.range,
        current: row.current,
    };
    var.rows.iter().map(row_of).collect()
}

/// A PHP variable, answered from the buffer: the caret goes to its declaration, or the
/// occurrences show in the popup (`usages`: Show Usages).
pub fn variable_flow(
    jumper: &Jumper,
    var: VarJump,
    usages: bool,
    anchor: Option<NameAnchor>,
    window: &mut Window,
    cx: &mut App,
) {
    let path = jumper.from.path.clone();
    let rows = variable_rows(&var, &path);
    match variable_plan(&var, usages) {
        VarPlan::Declaration(row, column) => {
            let place = Place { path, row, column };
            jumper.jump_to(&place, cx);
        }
        VarPlan::NoDeclaration => {
            let text = format!("No definition found for `{}`.", var.name);
            jumper.toast(&text, ToastTone::Info, cx);
        }
        VarPlan::NoUsages => {
            let text = no_usages_text(&var.name, false);
            jumper.toast(&text, ToastTone::Info, cx);
        }
        VarPlan::Row => {
            if let Some(row) = rows.iter().find(|row| !row.current) {
                jumper.jump_to(&row.place, cx);
            }
        }
        VarPlan::Popup => {
            let label = kind_label("variable", var.is_param);
            let head = Head {
                bold: format!("{label} {}", var.name),
                muted: folder_text(&path),
            };
            let shown = Shown {
                head,
                rows,
                next: None,
                timed_out: false,
                loading: false,
            };
            open_usages(shown, popup_hooks(jumper, None), anchor, window, cx);
        }
    }
}

#[cfg(test)]
#[path = "usages_tests.rs"]
mod tests;
