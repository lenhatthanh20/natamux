//! The replace flow of Replace in Files (T-0432): Replace (one row, no confirm), Replace All in
//! File (no confirm) and Replace All (a confirm with the counts first). The daemon replaces;
//! files with unsaved edits are never sent. A toast tells what was replaced and skipped, then
//! the search runs again. Also the footer of the dialog: key hints, Open in Editor, Replace All.

use gpui::ClickEvent;
use natamux_proto::workspaces::search::{ReplaceAnswer, ReplaceRequest};
use ui::prelude::*;

use super::file_search::{FileSearch, SearchMode};
use super::file_search_rules::{
    ReplacePlan, ReplaceScope, SearchRow, confirm_text, line_of, replace_plan, toast_text,
};
use crate::components::button_style::{action_button, busy, key_hint};
use crate::components::chips::Kbd;
use crate::components::confirm::Confirm;
use crate::components::toast_rules::ToastTone;

pub const REPLACE_FAILED: &str = "Could not replace in files.";

impl FileSearch {
    fn can_replace(&self) -> bool {
        self.mode == SearchMode::Replace && !self.replacing && self.answer.is_some()
    }

    fn plan(&self, scope: &ReplaceScope) -> Option<ReplacePlan> {
        let answer = self.answer.as_ref()?;
        Some(replace_plan(answer, scope, &self.dismissed, &self.unsaved))
    }

    /// Replace (Mod+Shift+1): the matches of the selected row, then the next row is selected.
    pub(super) fn replace_selected(&mut self, cx: &mut Context<Self>) {
        let (Some(answer), Some(row)) =
            (self.answer.clone(), self.rows.get(self.selected).copied())
        else {
            return;
        };
        if !self.can_replace() {
            return;
        }
        let Some(path) = answer.files.get(row.file()).map(|file| file.path.clone()) else {
            return;
        };
        let scope = match row {
            SearchRow::Header { .. } => ReplaceScope::File(path),
            SearchRow::Match { file, line } => match line_of(&answer, file, line) {
                Some(found) => ReplaceScope::Line((path, found.line)),
                None => return,
            },
        };
        // The row after it stays selected when the list comes back without this one.
        self.selected = (self.selected + 1).min(self.rows.len().saturating_sub(1));
        self.send(&scope, cx);
    }

    /// Replace All in File, the action of a header.
    pub(super) fn replace_file(&mut self, file: usize, cx: &mut Context<Self>) {
        let path = self
            .answer
            .as_ref()
            .and_then(|answer| answer.files.get(file))
            .map(|found| found.path.clone());
        if let Some(path) = path.filter(|_| self.can_replace()) {
            self.send(&ReplaceScope::File(path), cx);
        }
    }

    /// Replace All (Mod+Alt+Enter): every listed match but the dismissed rows', after a confirm.
    pub(super) fn replace_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_replace() {
            return;
        }
        let truncated = self.answer.as_ref().and_then(|answer| answer.truncated);
        let Some(plan) = self.plan(&ReplaceScope::All) else {
            return;
        };
        if plan.files.is_empty() && plan.unsaved == 0 {
            return;
        }
        let (title, text) = confirm_text(&plan, truncated);
        let this = cx.weak_entity();
        Confirm::new(title, text, "Replace All", move |_, cx| {
            let plan = plan.clone();
            this.update(cx, |this, cx| this.request(plan, cx)).ok();
        })
        .open_over(window, cx);
    }

    fn send(&mut self, scope: &ReplaceScope, cx: &mut Context<Self>) {
        // A dismissed row has nothing to send.
        if let Some(plan) = self
            .plan(scope)
            .filter(|plan| plan.unsaved + plan.files.len() > 0)
        {
            self.request(plan, cx);
        }
    }

    /// Sends the plan with the query the answer is for, so the daemon finds the same matches.
    fn request(&mut self, plan: ReplacePlan, cx: &mut Context<Self>) {
        let unsaved = plan.unsaved;
        if plan.files.is_empty() {
            self.replaced(Some(ReplaceAnswer::default()), unsaved, cx);
            return;
        }
        let (Some(query), Some(source)) = (
            self.searched.clone(),
            self.dashboard.read(cx).source().cloned(),
        ) else {
            return;
        };
        let form = self.form(cx);
        let request = ReplaceRequest {
            query,
            with: form.with.clone(),
            preserve_case: form.keeps_case(),
            files: plan.files,
        };
        let answer = source.replace_in_files(&self.task_id, request);
        self.set_replacing(true, cx);
        self._replace = Some(cx.spawn(async move |this, cx| {
            let answer = answer.await.ok();
            this.update(cx, |this, cx| this.replaced(answer, unsaved, cx))
                .ok();
        }));
    }

    /// While a replace is out the fields cannot be edited.
    fn set_replacing(&mut self, replacing: bool, cx: &mut Context<Self>) {
        self.replacing = replacing;
        for text_box in [&self.field, &self.replace, &self.folder, &self.mask] {
            text_box.set_read_only(replacing, cx);
        }
        cx.notify();
    }

    fn replaced(&mut self, answer: Option<ReplaceAnswer>, unsaved: usize, cx: &mut Context<Self>) {
        self.set_replacing(false, cx);
        let (text, detail) = match &answer {
            Some(answer) => toast_text(answer, unsaved),
            None => (REPLACE_FAILED.to_owned(), None),
        };
        let tone = if answer.is_none() || detail.is_some() {
            ToastTone::Error
        } else {
            ToastTone::Success
        };
        self.dashboard
            .update(cx, |dashboard, cx| dashboard.toast(&text, tone, detail, cx));
        self.run_search(cx);
    }

    /// The key hints at the left; Open in Editor, and Replace All in Replace mode, at the right.
    pub(super) fn render_footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let replace = self.mode == SearchMode::Replace;
        let mut hints = vec![("enter", "Open")];
        if replace {
            hints.push(("mod-shift-1", "Replace"));
        }
        hints.extend([("delete", "Dismiss"), ("alt-down", "History")]);
        let hints = hints.into_iter().map(|(keys, text)| {
            h_flex().gap_1().child(Kbd::new(keys)).child(
                Label::new(text)
                    .size(LabelSize::Custom(rems_from_px(12_f32)))
                    .color(Color::Muted),
            )
        });
        let none = self.rows.is_empty();
        let open = action_button("file-search-open", "Open in Editor")
            .disabled(none)
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.open_row(this.selected, window, cx)
            }));
        let off = none || !self.can_replace();
        let all = replace.then(|| {
            busy(
                action_button("file-search-replace-all", "Replace All")
                    .key_binding(key_hint("mod-alt-enter", off))
                    .disabled(off),
                self.replacing,
            )
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.replace_all(window, cx)))
        });
        h_flex()
            .flex_none()
            .h(rems_from_px(46_f32))
            .px(rems_from_px(12_f32))
            .gap(rems_from_px(8_f32))
            .border_t_1()
            .border_color(cx.theme().colors().border)
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(rems_from_px(12_f32))
                    .children(hints),
            )
            .child(open)
            .children(all)
    }
}
