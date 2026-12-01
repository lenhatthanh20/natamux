//! The text of a diff side changes into the next one with the fewest edits, so the caret and the
//! rows above an edit stay. A large diff brings edits worked out on a background thread (C7).

use std::time::Instant;

use super::super::text_input::TextInput;
use crate::text::minimal::{self, Edit};

/// The edits from the side's text at `version` to its next text.
pub struct Prepared {
    pub version: u64,
    pub edits: Vec<Edit>,
}

/// Puts `text` into the side. `prepared` counts only while the side still has the text it was
/// worked out from; else the edits are worked out here.
pub(super) fn put_text(
    input: &mut TextInput,
    text: &str,
    prepared: Option<Prepared>,
    now: Instant,
) {
    let model = &mut input.model;
    if model.text().is_empty() {
        // Not a new model: its version would start again at 0, and the caches kept by version
        // (guides, outline) would keep showing the empty text.
        model.set_text(text, now);
        model.move_to(0);
        return;
    }
    match prepared.filter(|prepared| prepared.version == model.version()) {
        Some(prepared) if prepared.edits.is_empty() => {}
        Some(Prepared { edits, .. }) => {
            let selection = model.selection();
            let map = |at: usize| minimal::map_offset(&edits, at);
            let (anchor, head) = (map(selection.anchor), map(selection.head));
            model.edit_all(&edits, anchor, head, now);
            model.set_marked(None);
        }
        None => {
            model.replace_minimal(text, now);
        }
    }
}
