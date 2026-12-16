//! The switch of the code index (T-0468, Settings > Editor). Off by default: the daemon builds no
//! index, so the lookups stay inside the open file and ask the daemon for nothing.
//! `app/appearance.rs::apply` keeps the value of `view.json` here, so `files/` and `git/` read it
//! without the dashboard.

use gpui::{App, Global};

/// The toast of a lookup that needs the index while it is off.
pub const OFF: &str = "The code index is off. Turn it on in Settings > Editor.";

struct CodeIndex(bool);

impl Global for CodeIndex {}

pub fn set(on: bool, cx: &mut App) {
    if cx.try_global::<CodeIndex>().is_some_and(|now| now.0 == on) {
        return;
    }
    cx.set_global(CodeIndex(on));
}

pub fn is_on(cx: &App) -> bool {
    cx.try_global::<CodeIndex>().is_some_and(|index| index.0)
}

#[cfg(test)]
#[path = "code_index_tests.rs"]
mod tests;
