//! Find (Mod+F), Go to line (Ctrl+G), Go to symbol (Mod+Shift+O) and Wrap long lines in the
//! editor tab (T-0316). The find bar sits under the header. The tools need the editor, so a
//! rendered Markdown file goes back to Source first.

use std::rc::Rc;

use gpui::{ClickEvent, Focusable as _, Stateful};
use natamux_proto::workspaces::symbols::SymbolHit;
use ui::{Tooltip, prelude::*};

use super::file_editor::FileEditor;
use super::file_editor_header::tool_button;
use super::outline_picker::open_outline;
use super::symbol_picker::open_workspace_symbols;
use super::usages::popup_hooks;
use super::usages_popup::{Head, Shown, open_declarations, open_usages};
use super::usages_rows::decl_row;
use crate::app::shortcuts::{
    FindInEditor, GoBack, GoForward, GoToDefinition, GoToLine, ReplaceInEditor, ShowOutline,
    ShowUsages, WorkspaceSymbols,
};
use crate::components::button_style::action_button;
use crate::components::colors::signal;
use crate::components::go_to_line::open_go_to_line;
use crate::components::segmented::Segmented;
use crate::git::change_rules::is_markdown;
use crate::git::editor_find::open_editor_find;
use crate::text_view::code_jump::NameAnchor;

impl FileEditor {
    pub(super) fn with_editor_tools(
        &self,
        root: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        root.on_action(
            cx.listener(|this, _: &FindInEditor, window, cx| this.find(false, window, cx)),
        )
        .on_action(cx.listener(|this, _: &ReplaceInEditor, window, cx| this.find(true, window, cx)))
        .on_action(cx.listener(|this, _: &GoToLine, window, cx| this.go_to_line(window, cx)))
        .on_action(cx.listener(|this, _: &ShowOutline, window, cx| this.outline(window, cx)))
        .on_action(cx.listener(|this, _: &GoToDefinition, window, cx| {
            this.go_to_definition(None, window, cx)
        }))
        .on_action(
            cx.listener(|this, _: &ShowUsages, window, cx| this.show_usages(None, window, cx)),
        )
        .on_action(
            cx.listener(|this, _: &WorkspaceSymbols, window, cx| {
                this.workspace_symbols(window, cx)
            }),
        )
        .on_action(cx.listener(|this, _: &GoBack, window, cx| this.go_back(window, cx)))
        .on_action(cx.listener(|this, _: &GoForward, window, cx| this.go_forward(window, cx)))
    }

    /// Choose Declaration with `hits` given, under `word`: the `editor-choose-declaration`
    /// shot. The fake index has one definition of each name, so the shot brings its own rows.
    pub fn shot_declarations(
        &self,
        word: &str,
        hits: Vec<SymbolHit>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rows = hits.into_iter().map(|hit| decl_row(word, hit)).collect();
        let anchor = self.shot_anchor(word, cx);
        open_declarations(rows, false, Rc::new(|_, _, _| {}), anchor, window, cx);
    }

    /// The usages popup of the name `word` (its last place in the text), through the same flow
    /// as Shift+F12 on it: the `editor-usages` shot. The fake daemon answers.
    pub fn shot_usages(&mut self, word: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.body.as_ref().map(|body| body.read(cx).text(cx));
        let at = text.and_then(|text| text.rfind(word));
        self.show_usages(at, window, cx);
    }

    /// The usages popup in its slow state, "Searching…": the `editor-usages-searching` shot.
    pub fn shot_usages_searching(&self, word: &str, window: &mut Window, cx: &mut Context<Self>) {
        let anchor = self.shot_anchor(word, cx);
        let head = Head {
            bold: format!("Function {word}"),
            muted: "\u{2026}/src".to_owned(),
        };
        let shown = Shown {
            head,
            rows: Vec::new(),
            next: None,
            timed_out: false,
            loading: true,
        };
        let hooks = popup_hooks(&self.site(cx).jumper(), None);
        open_usages(shown, hooks, anchor, window, cx);
    }

    /// The hint over `word`, with `text` in it: the `editor-hover-hint` shot.
    pub fn shot_hint(&self, word: &str, text: &str, cx: &mut Context<Self>) {
        let Some(view) = self.body.as_ref().map(|body| body.read(cx).view().clone()) else {
            return;
        };
        if let Some(at) = view.text_box().text(cx).rfind(word) {
            view.shot_link(word, cx);
            view.set_hint(at, Some(text.to_owned()), cx);
        }
    }

    /// Where the popup of a shot opens: under the last place of `word`.
    fn shot_anchor(&self, word: &str, cx: &App) -> Option<NameAnchor> {
        let view = self.body.as_ref()?.read(cx).view().clone();
        let at = view.text_box().text(cx).rfind(word)?;
        view.jump_at(Some(at), cx)?.anchor
    }

    /// Go to symbol in workspace with `query` typed: the `editor-workspace-symbols` shot.
    pub fn shot_symbols(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        let picker =
            open_workspace_symbols(&self.dashboard, &self.task_id, |_, _, _| {}, window, cx);
        if let Some(picker) = picker {
            picker.update(cx, |picker, cx| picker.shot_query(query, window, cx));
        }
    }

    /// The Mod+hover underline on `word`: the `editor-link-hover` shot.
    pub fn shot_link(&self, word: &str, cx: &mut Context<Self>) {
        let Some(view) = self.body.as_ref().map(|body| body.read(cx).view().clone()) else {
            return;
        };
        view.shot_link(word, cx);
    }

    /// Find with `term` typed: the `editor-find` shot.
    pub fn shot_find(&mut self, term: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.find(false, window, cx);
        if let Some(find) = &self.find {
            find.update(cx, |find, cx| find.set_term(term, window, cx));
        }
    }

    /// Replace with `term` and `with` typed: the `editor-replace` shot.
    pub fn shot_replace(
        &mut self,
        term: &str,
        with: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.shot_find(term, window, cx);
        if let Some(find) = &self.find {
            find.update(cx, |find, cx| find.set_replace(with, window, cx));
        }
    }

    /// The find bar; `replace` with its Replace row (Mod+Alt+F).
    pub(super) fn find(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.set_rendered(false, window, cx);
        let Some(body) = self.body.clone() else {
            return;
        };
        let target = Rc::new(body.read(cx).view().clone());
        open_editor_find(&mut self.find, target, replace, window, cx, |this| {
            &mut this.find
        });
    }

    pub fn go_to_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_rendered(false, window, cx);
        let Some(body) = self.body.as_ref().map(|body| body.downgrade()) else {
            return;
        };
        open_go_to_line(
            move |line, column, window, cx| {
                body.update(cx, |body, cx| body.go_to(line, column, window, cx))
                    .ok();
            },
            window,
            cx,
        );
    }

    pub fn outline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_rendered(false, window, cx);
        let Some(body) = self.body.clone() else {
            return;
        };
        let items = body.read(cx).view().outline_rows(cx);
        let body = body.downgrade();
        open_outline(
            items,
            move |row, column, window, cx| {
                body.update(cx, |body, cx| {
                    body.go_to(row + 1, Some(column + 1), window, cx)
                })
                .ok();
            },
            window,
            cx,
        );
    }

    /// The header's Wrap long lines toggle, once the body is there and shows. Not stored.
    pub(super) fn wrap_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.rendered {
            return None;
        }
        let on = self.body.as_ref()?.read(cx).wraps(cx);
        Some(
            tool_button("file-wrap", "text-wrap", "Wrap long lines", IconSize::Small)
                .toggle_state(on)
                .tooltip(Tooltip::text("Wrap long lines"))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    if let Some(body) = &this.body {
                        body.update(cx, |body, cx| body.toggle_wrap(cx));
                    }
                    cx.notify();
                }))
                .into_any_element(),
        )
    }

    /// The banner of a file that changed on disk while it has a draft.
    pub(super) fn render_banner(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        h_flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap_2()
            .px_3()
            .py_1p5()
            .border_b_1()
            .border_color(colors.border)
            .child(
                div().flex_1().min_w_0().child(
                    Label::new("This file changed on disk.")
                        .size(LabelSize::Small)
                        .color(Color::Custom(signal(cx).fg)),
                ),
            )
            .child(
                action_button("file-reload", "Reload")
                    .label_size(LabelSize::Small)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.reload(cx))),
            )
            .child(
                action_button("file-keep-mine", "Keep mine")
                    .label_size(LabelSize::Small)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.keep_mine(cx))),
            )
    }

    /// Source | Rendered, for a Markdown file once its text shows.
    pub(super) fn view_switch(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !is_markdown(&self.path) || self.body.is_none() {
            return None;
        }
        let this = cx.entity();
        Some(
            Segmented::new(
                "editor-view",
                &self.view_focus,
                [
                    ("Source".into(), IconName::FileCode),
                    ("Rendered".into(), IconName::FileMarkdown),
                ],
                usize::from(self.rendered),
                move |index, window, cx| {
                    this.update(cx, |this, cx| this.set_rendered(index == 1, window, cx));
                },
            )
            .into_any_element(),
        )
    }

    /// Open in editor of the diff, or a file picked by name with a line: the cursor goes to
    /// `line` and `column` (1-based) once the text is there.
    pub fn go_to_when_ready(&mut self, line: u32, column: Option<u32>, cx: &mut Context<Self>) {
        self.go_to = Some((line, column));
        self.go_to_len = None;
        cx.notify();
    }

    /// Like `go_to_when_ready`, and `len` characters are selected from there when it is given.
    pub fn go_to_match_when_ready(
        &mut self,
        line: u32,
        column: Option<u32>,
        len: Option<u32>,
        cx: &mut Context<Self>,
    ) {
        self.go_to_when_ready(line, column, cx);
        self.go_to_len = len;
    }

    /// Goes to the line asked for, in the Source view, once the editor is there.
    pub(super) fn go_to_asked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(body) = self.body.clone().filter(|_| self.go_to.is_some()) else {
            return;
        };
        let Some((line, column)) = self.go_to.take() else {
            return;
        };
        let len = self.go_to_len.take();
        self.set_rendered(false, window, cx);
        body.update(cx, |body, cx| match len {
            Some(len) => body.select_match(line, column, len, window, cx),
            None => body.go_to(line, column, window, cx),
        });
        window.focus(&body.read(cx).focus_handle(cx), cx);
    }

    /// The file was read or saved: the gutter's change marks ask for the last commit's text
    /// again.
    pub(super) fn refresh_marks(&self, cx: &mut Context<Self>) {
        let disk = self.disk.as_ref().and_then(|file| file.text.clone());
        self.marks
            .update(cx, |marks, cx| marks.refresh(disk.as_deref(), cx));
    }

    pub(super) fn find_bar(&self) -> Option<AnyElement> {
        self.find.clone().map(|find| find.into_any_element())
    }
}
