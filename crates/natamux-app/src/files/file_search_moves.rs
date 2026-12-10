//! What the keys and the row actions of Find in Files do (T-0432): move, fold, dismiss, open a
//! row, switch the mode and the toggles. Up and Down also work from the fields; Left, Right and
//! Delete only with the focus in the list. Escape and Tab are the dialog layer's.

use gpui::{DismissEvent, KeyDownEvent};
use ui::prelude::*;

use super::file_search::{FileSearch, SearchMode, Switch};
use super::file_search_rules::{SearchRow, header_of, line_of, step_row, toggle_dismissed};

/// Rows Page Up and Page Down move.
const PAGE: usize = 10;

impl FileSearch {
    pub(super) fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.rows.len() {
            self.selected = index;
            self.moved(cx);
        }
    }

    fn step(&mut self, down: bool, page: Option<usize>, cx: &mut Context<Self>) {
        self.selected = step_row(self.rows.len(), self.selected, down, page);
        self.moved(cx);
    }

    pub(super) fn set_mode(&mut self, mode: SearchMode, cx: &mut Context<Self>) {
        if self.mode != mode {
            let key = self.selected_key();
            self.mode = mode;
            self.rebuild(key);
            self.changed(cx);
        }
    }

    pub(super) fn toggle(&mut self, switch: Switch, cx: &mut Context<Self>) {
        let options = &mut self.options;
        match switch {
            Switch::Case => options.match_case = !options.match_case,
            Switch::Word => options.whole_word = !options.whole_word,
            Switch::Regex => options.regex = !options.regex,
            Switch::KeepCase => self.preserve_case = !self.preserve_case,
        }
        self.edited(cx);
        self.changed(cx);
    }

    pub(super) fn set_scope(&mut self, in_folder: bool, cx: &mut Context<Self>) {
        self.in_folder = in_folder;
        self.edited(cx);
        self.changed(cx);
    }

    /// Folds the file of `file`, or opens it.
    pub(super) fn fold(&mut self, file: usize, open: bool, cx: &mut Context<Self>) {
        let Some(found) = self.answer.as_ref().and_then(|a| a.files.get(file)) else {
            return;
        };
        let path = found.path.clone();
        if open {
            self.folded.remove(&path);
        } else {
            self.folded.insert(path.clone());
        }
        self.rebuild(Some((path, None)));
        self.moved(cx);
    }

    /// Left and Right in the list.
    fn fold_key(&mut self, open: bool, cx: &mut Context<Self>) {
        match self.rows.get(self.selected).copied() {
            Some(SearchRow::Header { file }) => self.fold(file, open, cx),
            Some(SearchRow::Match { .. }) if !open => {
                if let Some(header) = header_of(&self.rows, self.selected) {
                    self.select(header, cx);
                }
            }
            _ => {}
        }
    }

    /// Dismiss, or bring back, the row at `index`. In Find mode it leaves the list.
    pub(super) fn dismiss(&mut self, index: usize, cx: &mut Context<Self>) {
        let (Some(answer), Some(row)) = (self.answer.clone(), self.rows.get(index).copied()) else {
            return;
        };
        toggle_dismissed(&answer, row, &mut self.dismissed);
        let key = self.selected_key();
        self.rebuild(key);
        if self.mode == SearchMode::Find {
            self.selected = index.min(self.rows.len().saturating_sub(1));
        }
        self.moved(cx);
    }

    /// Enter: a search when the fields changed since the last one, else the row opens.
    fn enter(&mut self, in_list: bool, window: &mut Window, cx: &mut Context<Self>) {
        let fresh = self.debounce.is_none() && self.last_query == Some(self.form(cx).query());
        if in_list || fresh {
            self.open_row(self.selected, window, cx);
        } else {
            self.run_search(cx);
        }
    }

    /// The dialog closes and the editor opens the file with the match selected. A header opens
    /// its first match.
    pub(super) fn open_row(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(answer), Some(row)) = (self.answer.clone(), self.rows.get(index).copied()) else {
            return;
        };
        let line = match row {
            SearchRow::Match { file, line } => line_of(&answer, file, line),
            SearchRow::Header { file } => line_of(&answer, file, 0),
        };
        let (Some(file), Some(line)) = (answer.files.get(row.file()), line) else {
            return;
        };
        let len = line
            .ranges
            .first()
            .map_or(0, |(from, to)| to.saturating_sub(*from));
        let (path, number, column) = (file.path.clone(), line.line, line.column);
        self.selected = index;
        self.changed(cx);
        cx.emit(DismissEvent);
        let (dashboard, task) = (self.dashboard.clone(), self.task_id.clone());
        window.defer(cx, move |_, cx| {
            dashboard.update(cx, |dashboard, cx| {
                dashboard.open_file_match(&task, &path, number, column, len, cx)
            });
        });
    }

    pub(super) fn on_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let held = &event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        let in_list = self.list_focus.is_focused(window);
        let plain = !held.modified();
        let secondary = held.secondary();
        let mac = cfg!(target_os = "macos");
        match key {
            "down" | "up" if plain => self.step(key == "down", None, cx),
            "pagedown" | "pageup" if plain => self.step(key == "pagedown", Some(PAGE), cx),
            "down" if held.alt && !secondary && !held.shift => self.open_history(window, cx),
            "left" | "right" if plain && in_list => self.fold_key(key == "right", cx),
            "enter" if plain => self.enter(in_list, window, cx),
            "enter" if secondary && held.alt => self.replace_all(window, cx),
            "delete" if plain && in_list => self.dismiss(self.selected, cx),
            "backspace" if mac && held.platform && in_list => self.dismiss(self.selected, cx),
            "1" | "!" if secondary && held.shift => self.replace_selected(cx),
            "h" if secondary && held.shift && !held.alt => self.set_mode(SearchMode::Replace, cx),
            "f" if secondary && held.shift && !held.alt => self.set_mode(SearchMode::Find, cx),
            _ => match switch_of(key, held) {
                Some(switch) => self.toggle(switch, cx),
                None => return,
            },
        }
        cx.stop_propagation();
    }
}

/// The toggle keys: Alt+C, Alt+W, Alt+R; on macOS Cmd+Alt+C and Cmd+Alt+R (Cmd+Alt+W is a
/// global key there).
fn switch_of(key: &str, held: &gpui::Modifiers) -> Option<Switch> {
    let mac = cfg!(target_os = "macos");
    let chord = if mac {
        held.platform && held.alt && !held.control && !held.shift
    } else {
        held.alt && !held.control && !held.platform && !held.shift
    };
    match key {
        "c" if chord => Some(Switch::Case),
        "w" if chord && !mac => Some(Switch::Word),
        "r" if chord => Some(Switch::Regex),
        _ => None,
    }
}
