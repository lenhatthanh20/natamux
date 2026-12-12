//! Find (Mod+F), Go to line (Ctrl+G) and Go to symbol (Mod+Shift+O) in the diff of the Changes
//! tab (T-0316). Go to line and the symbols use the working tree's side; find searches the side
//! that has the focus. The find bar sits under the toolbar.

use std::rc::Rc;

use gpui::WeakEntity;
use ui::{ContextMenu, prelude::*};

use super::ChangesView;
use crate::app::shortcuts::{
    FindInEditor, GoToDefinition, GoToLine, OpenInEditor, ShowOutline, ShowUsages,
};
use crate::components::go_to_line::open_go_to_line;
use crate::components::menu::icon_entry;
use crate::files::definition_hints::ask_hint;
use crate::files::definitions::{Site, go_to_declaration, show_usages};
use crate::files::nav_history::Place;
use crate::files::outline_picker::open_outline;
use crate::git::change_rules::{BodyKind, opens_in_editor};
use crate::git::diff_view::DiffEvent;
use crate::git::editor_find::open_editor_find;
use crate::text_view::code_jump::Jump;
use crate::text_view::diff_side::DiffSide;

/// "Open in Editor" for the right-click menu of the diff: off for a file Open in editor cannot
/// open (`opens_in_editor`), as the toolbar's button is.
pub(super) fn open_in_editor_item(
    menu: ContextMenu,
    view: &WeakEntity<ChangesView>,
    cx: &App,
) -> ContextMenu {
    let can_open = view
        .upgrade()
        .is_some_and(|view| view.read(cx).can_open_in_editor(cx));
    let view = view.clone();
    menu.item(
        icon_entry("Open in Editor", "file-code")
            .disabled(!can_open)
            .handler(move |window, cx| {
                view.update(cx, |view, cx| view.open_in_editor(window, cx))
                    .ok();
            }),
    )
}

impl ChangesView {
    /// The shown file is there as text, so Open in editor can open it.
    pub(super) fn can_open_in_editor(&self, cx: &App) -> bool {
        self.shown_entry(cx)
            .is_some_and(|entry| opens_in_editor(self.body_kind(), entry.status))
    }

    /// The side of the shown diff that has the focus, if one has.
    pub fn focused_diff_side(&self, window: &Window, cx: &App) -> Option<DiffSide> {
        self.diff.read(cx).side_with_focus(window, cx)
    }

    pub(super) fn with_editor_tools(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|view, _: &FindInEditor, window, cx| view.find(window, cx)))
            .on_action(cx.listener(|view, _: &GoToLine, window, cx| view.go_to_line(window, cx)))
            .on_action(cx.listener(|view, _: &ShowOutline, window, cx| view.outline(window, cx)))
            .on_action(cx.listener(|view, _: &GoToDefinition, window, cx| {
                view.go_to_definition(None, window, cx)
            }))
            .on_action(
                cx.listener(|view, _: &ShowUsages, window, cx| view.show_usages(None, window, cx)),
            )
            .on_action(
                cx.listener(|view, _: &OpenInEditor, window, cx| view.open_in_editor(window, cx)),
            )
    }

    pub(super) fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.diff.read(cx).focused_side(window, cx) else {
            return;
        };
        open_editor_find(&mut self.find, Rc::new(target), false, window, cx, |view| {
            &mut view.find
        });
    }

    fn go_to_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.diff.read(cx).ready() {
            return;
        }
        let diff = self.diff.downgrade();
        open_go_to_line(
            move |line, column, window, cx| {
                diff.update(cx, |diff, cx| diff.go_to_new_line(line, column, window, cx))
                    .ok();
            },
            window,
            cx,
        );
    }

    fn outline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(items) = self.diff.read(cx).outline_rows(cx) else {
            return;
        };
        let diff = self.diff.downgrade();
        open_outline(
            items,
            move |row, column, window, cx| {
                diff.update(cx, |diff, cx| {
                    diff.go_to_new_line(row + 1, Some(column + 1), window, cx)
                })
                .ok();
            },
            window,
            cx,
        );
    }

    /// A Mod+click, Show Usages or Mod+hover asked: run it now that a window is at hand.
    pub(super) fn take_definition(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(event) = self.definition_asked.take() {
            cx.defer_in(window, move |view, window, cx| match event {
                DiffEvent::GoToDefinition(at) => view.go_to_definition(Some(at), window, cx),
                DiffEvent::HoverLookup(at) => view.hover_lookup(at, window, cx),
                _ => {}
            });
        }
    }

    /// The request of the working tree's side at byte `at` (None: the caret): where it is asked
    /// from, and what the buffer says about the name.
    fn lookup_at(&self, at: Option<usize>, window: &Window, cx: &App) -> Option<(Site, Jump)> {
        let (task, path) = (self.task_id.clone()?, self.shown_path(cx)?);
        let (jump, (row, column)) = self.diff.read(cx).definition_at(at, window, cx)?;
        let from = Place {
            path: path.clone(),
            row,
            column,
        };
        let site = Site {
            dashboard: self.dashboard.clone(),
            task,
            path,
            from,
        };
        Some((site, jump))
    }

    /// F12, Mod+click and the right-click item on the working tree's side. A local answer opens
    /// the file in the editor tab at the definition, as an answer in another file does.
    fn go_to_definition(&mut self, at: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((site, jump)) = self.lookup_at(at, window, cx) {
            go_to_declaration(site, jump, window, cx);
        }
    }

    /// Shift+F12 and the right-click row Show Usages.
    fn show_usages(&mut self, at: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((site, jump)) = self.lookup_at(at, window, cx) {
            show_usages(site, jump, window, cx);
        }
    }

    /// Mod held and the pointer rested on the name at shown byte `at`: its hint.
    fn hover_lookup(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((site, jump)) = self.lookup_at(Some(at), window, cx) else {
            return;
        };
        let diff = self.diff.clone();
        let show = move |text: Option<String>, cx: &mut App| {
            diff.update(cx, |diff, cx| diff.set_hint(at, text, cx))
        };
        ask_hint(site, jump, show, window, cx);
    }

    /// Open in editor (F4, the toolbar's button, the diff's menu): the shown file in the editor
    /// tab, the cursor on the line of the diff's caret.
    pub(super) fn open_in_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(task), Some(entry)) = (self.task_id.clone(), self.shown_entry(cx)) else {
            return;
        };
        let kind = self.body_kind();
        if !self.can_open_in_editor(cx) {
            return;
        }
        let line = (kind == BodyKind::Text)
            .then(|| self.diff.read(cx).new_line_for_editor(window, cx))
            .flatten();
        self.dashboard.update(cx, |dashboard, cx| {
            dashboard.open_file_at(&task, &entry.path, (line.unwrap_or(1), None), cx)
        });
    }

    /// The find bar, while its side is still one of the diff's; a rebuilt diff drops it.
    pub(super) fn find_bar(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let find = self.find.clone()?;
        let target = find.read(cx).target().id();
        if !self.diff.read(cx).shows_side(target) {
            find.update(cx, |find, cx| find.clear(cx));
            self.find = None;
            return None;
        }
        Some(find.into_any_element())
    }
}
