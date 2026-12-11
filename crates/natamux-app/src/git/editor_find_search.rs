//! The scan of the find bar (T-0438): the term compiled once, and a big text searched on a
//! background thread.

use std::ops::Range;
use std::sync::Arc;

use gpui::{App, Context};

use super::EditorFind;
use crate::git::editor_find_rules::{BACKGROUND_FROM, BadRegex, Matcher, first_after};

impl EditorFind {
    pub(super) fn run(&mut self, cx: &mut Context<Self>) {
        self.search(false, cx);
    }

    /// The matcher of the term, compiled again only when the term or the options changed.
    fn matcher(&mut self, cx: &App) -> Result<Option<Arc<Matcher>>, BadRegex> {
        let term = self.term(cx);
        let options = self.options;
        if let Some((old, old_options, result)) = &self.compiled
            && *old == term
            && *old_options == options
        {
            return result.clone();
        }
        let result = Matcher::new(&term, options).map(|found| found.map(Arc::new));
        self.compiled = Some((term, options, result.clone()));
        result
    }

    /// Searches the text. A big text is scanned in the background unless `now`: Replace goes to
    /// the next match at once and needs the new matches.
    pub(super) fn search(&mut self, now: bool, cx: &mut Context<Self>) {
        self.search_id += 1;
        self.scan = None;
        let compiled = self.matcher(cx);
        self.invalid = compiled.is_err();
        let Ok(Some(matcher)) = compiled else {
            self.show(Vec::new(), cx);
            return;
        };
        let mut found = Vec::new();
        let mut big = None;
        self.target.read_text(cx, &mut |text: &str| {
            if now || text.len() <= BACKGROUND_FROM {
                found = matcher.find_ranges(text);
            } else {
                big = Some(text.to_owned());
            }
        });
        let Some(text) = big else {
            self.show(found, cx);
            return;
        };
        let id = self.search_id;
        let scan = cx
            .background_executor()
            .spawn(async move { matcher.find_ranges(&text) });
        self.scan = Some(cx.spawn(async move |find, cx| {
            let found = scan.await;
            find.update(cx, |find, cx| {
                if find.search_id == id {
                    find.show(found, cx);
                }
            })
            .ok();
        }));
    }

    /// The matches of the last search are in.
    fn show(&mut self, matches: Vec<Range<usize>>, cx: &mut Context<Self>) {
        self.first = first_after(&matches, self.target.caret(cx));
        // The same matches keep the active one: the editor tells of an edit one effect late, so
        // this also runs after Replace has gone to the next match.
        if matches != self.matches {
            self.active = None;
        }
        self.matches = matches;
        self.draw(cx);
    }
}
