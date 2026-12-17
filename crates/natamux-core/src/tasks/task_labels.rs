//! The labels of a task: the normal form, the limits of a request, and the fit for callers
//! that must not fail.

use serde_json::{Value, json};

use crate::zod::{Issues, Length, Rule, array, at, string, too_big};

/// `z.array(z.string()...)` of labels with the given checks.
pub fn labels(value: &Value, path: &[Value], rules: &[Rule], issues: &mut Issues) -> Option<Value> {
    array(
        Some(value),
        path,
        Length::default(),
        issues,
        |each, at_path, issues| string(Some(each), at_path, rules, issues).map(Value::from),
    )
    .map(Value::Array)
}

/// Most labels a task may carry, and the most characters of one label.
pub const MAX_LABELS: usize = 10;
pub const MAX_LABEL_CHARS: usize = 24;
/// Most items of a labels array in a request; the dedupe below is quadratic.
const MAX_LABEL_ITEMS: usize = 1000;

/// Trim, lowercase, collapse spaces, drop empty and repeated labels; the first of a repeat stays.
pub fn normalise_labels<S: AsRef<str>>(raw: &[S]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for each in raw {
        let name = each
            .as_ref()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        if !name.is_empty() && !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

/// Labels that always pass the limits: normalised, each cut to `MAX_LABEL_CHARS`, no repeats,
/// at most `MAX_LABELS`. A name in `keep` is never dropped.
pub fn fit_labels<S: AsRef<str>>(names: &[S], keep: &[String]) -> Vec<String> {
    let cut = |list: Vec<String>| {
        let mut out: Vec<String> = Vec::new();
        for name in list {
            let short: String = name.chars().take(MAX_LABEL_CHARS).collect();
            let short = short.trim_end().to_owned();
            if !out.contains(&short) {
                out.push(short);
            }
        }
        out
    };
    let all = cut(normalise_labels(names));
    let keep = cut(normalise_labels(keep));
    let kept = all.iter().filter(|name| keep.contains(name)).count();
    let mut room = MAX_LABELS.saturating_sub(kept);
    let mut out = Vec::new();
    for name in all {
        if keep.contains(&name) {
            out.push(name);
        } else if room > 0 {
            room -= 1;
            out.push(name);
        }
    }
    out
}

/// Labels of a request body: the usual checks, then the shared normal form and its limits.
/// Stored labels do not go through here, so old tasks are never rewritten.
/// No per-item rules: empty and blank names are dropped by `normalise_labels`, not refused.
pub fn input_labels(value: &Value, path: &[Value], issues: &mut Issues) -> Option<Value> {
    input_labels_keeping(value, path, &[], issues)
}

/// `input_labels` for an update: a name the task already has passes the length limit, and the
/// count limit applies only when the list grows past the stored one. An old task was made
/// before the limits, so an edit must not fail on what it already holds.
pub fn input_labels_keeping(
    value: &Value,
    path: &[Value],
    stored: &[String],
    issues: &mut Issues,
) -> Option<Value> {
    if value
        .as_array()
        .is_some_and(|items| items.len() > MAX_LABEL_ITEMS)
    {
        issues.push(too_big("array", MAX_LABEL_ITEMS, path));
        return None;
    }
    let parsed = labels(value, path, &[], issues)?;
    let raw: Vec<&str> = parsed
        .as_array()
        .map(|items| items.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let names = normalise_labels(&raw);
    let stored = normalise_labels(stored);
    let before = issues.len();
    for (index, name) in names.iter().enumerate() {
        if name.chars().count() > MAX_LABEL_CHARS && !stored.contains(name) {
            issues.push(too_big("string", MAX_LABEL_CHARS, &at(path, index)));
        }
    }
    if names.len() > MAX_LABELS && names.len() > stored.len() {
        issues.push(too_big("array", MAX_LABELS, path));
    }
    (issues.len() == before).then(|| json!(names))
}
