//! The parse of the files of a diff side. A newer read of the same file edits the old tree and
//! parses from it, so one changed line costs a small parse, not a whole one (C7).

use std::sync::Arc;

use gpui::{AppContext as _, Context, Task};

use super::super::code_runs::input_edit;
use super::super::highlight::{PARSE_BUDGET, Syntax};
use super::super::text_input::TextInput;
use super::{Lang, Source};
use crate::git::diff_rows::line_ranges;

#[cfg(test)]
thread_local! {
    /// How many files were parsed, and how many of them from an edited old tree.
    static COUNTS: std::cell::Cell<(u32, u32)> = const { std::cell::Cell::new((0, 0)) };
}

/// The (parsed, edited) counts so far on this thread, for the tests.
#[cfg(test)]
pub(crate) fn counts() -> (u32, u32) {
    COUNTS.with(std::cell::Cell::get)
}

#[cfg(test)]
fn count(edited: bool) {
    COUNTS.with(|counts| {
        let (parsed, reused) = counts.get();
        counts.set((parsed + 1, reused + u32::from(edited)));
    });
}

/// The old parse of a file, moved by the edit to `text`. None when it is not of the old text
/// (a parse still running) or is of another language.
fn reuse(old: Option<Source>, text: &str, lang: Option<&'static Lang>) -> Option<Syntax> {
    let source = old?;
    let mut syntax = source.syntax?;
    let same = lang.is_some_and(|lang| lang.name == syntax.lang().name);
    if !same || !syntax.is_done() {
        return None;
    }
    syntax.edit(&input_edit(&source.text, text));
    Some(syntax)
}

/// The `needed` files of a diff with their parse: drawn at once; a parse that runs out of time
/// ends on a background thread and draws the side again (A5). `old` are the files shown now.
pub(super) fn parse_sources(
    texts: [&str; 2],
    needed: [bool; 2],
    lang: Option<&'static Lang>,
    mut old: [Option<Source>; 2],
    cx: &mut Context<TextInput>,
) -> ([Option<Source>; 2], Vec<Task<()>>) {
    let mut parses = Vec::new();
    let sources = [0, 1].map(|index| {
        if !needed[index] {
            return None;
        }
        let text: Arc<str> = Arc::from(texts[index]);
        let reused = reuse(old[index].take(), &text, lang);
        #[cfg(test)]
        count(reused.is_some());
        let mut syntax = reused.or_else(|| lang.and_then(|lang| Syntax::new(lang).ok()));
        if let Some(syntax) = syntax.as_mut()
            && !syntax.parse(&text, PARSE_BUDGET)
        {
            let job = syntax.job(text.clone());
            parses.push(cx.spawn(async move |input, cx| {
                let parsed = cx.background_spawn(async move { job.run() }).await;
                input
                    .update(cx, |input, cx| {
                        if let Some(code) = input.code.as_mut()
                            && let Some(diff) = code.diff.as_mut()
                            && let Some(Some(source)) = diff.sources.get_mut(index)
                            && let Some(syntax) = source.syntax.as_mut()
                            && syntax.finish(parsed)
                        {
                            code.colors += 1;
                            input.refresh_brackets();
                            cx.notify();
                        }
                    })
                    .ok();
            }));
        }
        Some(Source {
            lines: line_ranges(&text),
            text,
            syntax,
        })
    });
    (sources, parses)
}

#[cfg(test)]
#[path = "diff_parse_tests.rs"]
mod tests;
