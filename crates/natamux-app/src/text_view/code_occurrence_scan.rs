//! The search for the places of the selected text or the word at the caret (T-0445). It reads a
//! copy of the text on the background executor, and only the newest search shows its answer.

use std::ops::Range;
use std::sync::Arc;

use gpui::{AppContext as _, Context};

use super::super::code_occurrences::{find_marks, query_at};
use super::super::text_input::TextInput;
use super::{Code, OCCURRENCE_DELAY};

impl Code {
    /// Shows `found` when `generation` is the newest search and `version` is still the text.
    pub(in crate::text_view) fn keep_occurrences(
        &mut self,
        generation: u64,
        version: u64,
        found: Vec<Range<usize>>,
    ) -> bool {
        if generation != self.occurrences_gen || version != self.occurrences_version {
            return false;
        }
        self.occurrences = found;
        true
    }
}

impl TextInput {
    /// After a change of the text or the selection: when the query or the text is new, the old
    /// places go and a search starts after a short wait.
    pub(super) fn refresh_occurrences(&mut self, extra: &'static str, cx: &mut Context<Self>) {
        let query = query_at(self.model.text(), self.model.selection().range(), extra);
        let version = self.model.version();
        let Some(code) = self.code.as_mut() else {
            return;
        };
        if query == code.occurrences_of && version == code.occurrences_version {
            return;
        }
        code.occurrences.clear();
        code.occurrences_of = query.clone();
        code.occurrences_version = version;
        code.occurrences_gen += 1;
        let generation = code.occurrences_gen;
        code._occurrences = query.map(|query| {
            cx.spawn(async move |input, cx| {
                cx.background_executor().timer(OCCURRENCE_DELAY).await;
                // One memcpy on the UI thread; the scan itself runs off it.
                let copy = input.update(cx, |input, _| Arc::<str>::from(input.model.text()));
                let Ok(shared) = copy else {
                    return;
                };
                let found = cx
                    .background_spawn(async move { find_marks(&shared, &query, extra) })
                    .await;
                input
                    .update(cx, |input, cx| {
                        if let Some(code) = input.code.as_mut()
                            && code.keep_occurrences(generation, version, found)
                        {
                            cx.notify();
                        }
                    })
                    .ok();
            })
        });
    }
}
