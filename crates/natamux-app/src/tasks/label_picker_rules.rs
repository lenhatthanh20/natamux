//! The rules of the label picker (T-0466), with no gpui: what the type-ahead offers, the Create
//! row, adding a label within the name limits, and the comma split of typed text.

use natamux_core::tasks::task::{MAX_LABEL_CHARS, MAX_LABELS, fit_labels, normalise_labels};

use super::edit_rules::parse_labels;
use crate::components::label_colors::label_key;

/// Rows of the type-ahead list that show before it scrolls.
pub const VISIBLE_ROWS: usize = 8;

/// One row of the type-ahead list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Suggestion {
    /// A name no task has yet.
    Create(String),
    /// A label of some task, with the number of tasks that have it.
    Known { name: String, count: usize },
}

impl Suggestion {
    pub fn name(&self) -> &str {
        match self {
            Suggestion::Create(name) | Suggestion::Known { name, .. } => name,
        }
    }
}

/// The rows for `typed`. `known` is `all_labels` (most used first); labels in `chosen` are left
/// out. Nothing typed: every known label. Else the exact name, the names that start with it, a
/// Create row when the name is new, then the names that only contain it. So "rev" + Enter adds
/// `review`, and "view" + Enter creates `view`, not `preview`.
pub fn suggestions(known: &[(String, usize)], chosen: &[String], typed: &str) -> Vec<Suggestion> {
    let key = label_key(typed);
    let chosen: Vec<String> = chosen.iter().map(|name| label_key(name)).collect();
    let rank = |name: &str| -> Option<u8> {
        if key.is_empty() || name == key {
            Some(0)
        } else if name.starts_with(key.as_str()) {
            Some(1)
        } else if name.contains(key.as_str()) {
            Some(2)
        } else {
            None
        }
    };
    let mut rows: Vec<(u8, Suggestion)> = known
        .iter()
        .filter(|(name, _)| !chosen.contains(name))
        .filter_map(|(name, count)| {
            let row = Suggestion::Known {
                name: name.clone(),
                count: *count,
            };
            rank(name.as_str()).map(|rank| (rank, row))
        })
        .collect();
    // Stable: equal ranks keep the order of `known`.
    rows.sort_by_key(|(rank, _)| *rank);
    let taken = chosen.contains(&key) || known.iter().any(|(name, _)| *name == key);
    let is_new = !key.is_empty() && !taken;
    // The Create row goes before substring-only matches, so "ui" + Enter never adds `build`.
    let at = rows.iter().take_while(|(rank, _)| *rank < 2).count();
    let mut list: Vec<Suggestion> = rows.into_iter().map(|(_, row)| row).collect();
    if is_new {
        list.insert(at, Suggestion::Create(key));
    }
    list
}

/// The labels when Add task goes from one template to another: the labels of the `old` one leave,
/// those of the `new` one go before the user's own, which the limit never drops.
pub fn swap_labels(labels: &[String], old: &[String], new: &[String]) -> Vec<String> {
    let old = normalise_labels(old);
    let own: Vec<String> = labels
        .iter()
        .filter(|name| !old.contains(name))
        .cloned()
        .collect();
    let all: Vec<String> = new.iter().chain(&own).cloned().collect();
    fit_labels(&all, &own)
}

/// Why a label was not added. The daemon has the same limits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelError {
    TooLong,
    TooMany,
}

impl LabelError {
    pub fn message(self) -> String {
        match self {
            LabelError::TooLong => format!("A label has at most {MAX_LABEL_CHARS} characters."),
            LabelError::TooMany => format!("A task has at most {MAX_LABELS} labels."),
        }
    }
}

/// `chosen` with the normalised `name` at the end. An empty name, or one `chosen` has, changes
/// nothing.
pub fn add_label(chosen: &[String], name: &str) -> Result<Vec<String>, LabelError> {
    let key = label_key(name);
    let mut labels = chosen.to_vec();
    if key.is_empty() || chosen.iter().any(|known| label_key(known) == key) {
        return Ok(labels);
    }
    if key.chars().count() > MAX_LABEL_CHARS {
        return Err(LabelError::TooLong);
    }
    if chosen.len() >= MAX_LABELS {
        return Err(LabelError::TooMany);
    }
    labels.push(key);
    Ok(labels)
}

pub fn remove_label(chosen: &[String], name: &str) -> Vec<String> {
    let key = label_key(name);
    chosen
        .iter()
        .filter(|known| label_key(known) != key)
        .cloned()
        .collect()
}

/// Text with a comma: the names before the last comma, and the text after it, which stays in
/// the box. None without a comma.
pub fn split_typed(text: &str) -> Option<(Vec<String>, String)> {
    let (done, rest) = text.rsplit_once(',')?;
    Some((parse_labels(done), rest.trim_start().to_string()))
}

/// The highlighted row after Down (`down`) or Up, round the ends.
pub fn step(highlight: usize, len: usize, down: bool) -> usize {
    if len == 0 {
        return 0;
    }
    let at = highlight.min(len - 1);
    if down {
        (at + 1) % len
    } else {
        (at + len - 1) % len
    }
}

/// What Enter adds: the highlighted row, else the typed name. With nothing typed, only a row the
/// arrow keys moved to, so Enter in an empty box adds nothing by chance.
pub fn enter_choice(
    list: &[Suggestion],
    highlight: usize,
    typed: &str,
    moved: bool,
) -> Option<String> {
    let key = label_key(typed);
    if key.is_empty() && !moved {
        return None;
    }
    list.get(highlight)
        .map(|row| row.name().to_string())
        .or_else(|| (!key.is_empty()).then_some(key))
}

#[cfg(test)]
#[path = "label_picker_rules_tests.rs"]
mod tests;
