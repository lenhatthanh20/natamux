//! The editor tab of a workspace (`FileEditor.tsx`): the header (`file_editor_header.rs`), the
//! banner for a file that changed on disk, and the body. One editor per task and file; the
//! unsaved text is a draft in the `DraftStore`, so it stays when this view is dropped. It covers
//! the terminals in main, so its header ends with the Terminals button.

use std::rc::Rc;

use gpui::{Entity, FocusHandle, Focusable, Subscription};
use natamux_proto::workspaces::changes::{ChangeScope, ImageSide};
use natamux_proto::workspaces::files::WorkspaceFile;
use ui::prelude::*;

use super::draft_store::DraftStore;
use super::file_drafts::{
    FileDraft, close_question, edit_draft, editor_text, is_crlf, is_stale, keep_mine,
    revert_question,
};
use super::file_editor_body::{
    Edited, FileEditorBody, GoToDefinitionAsked, GoToLineAsked, HoverAsked,
};
use crate::app::dashboard::Dashboard;
use crate::app::shortcuts::SaveFile;
use crate::app::source::reason;
use crate::components::confirm::Confirm;
use crate::components::skeleton::SkeletonList;
use crate::components::toast_rules::ToastTone;
use crate::git::blame_marks::{BlameFailed, BlameMarks, Blocked};
use crate::git::change_rules::{is_markdown, split_path};
use crate::git::code_target::BlameTarget;
use crate::git::editor_find::EditorFind;
use crate::git::gutter_marks::GutterMarks;

pub struct FileEditor {
    pub(super) dashboard: Entity<Dashboard>,
    pub(super) task_id: String,
    pub(super) path: String,
    pub(super) store: Entity<DraftStore>,
    /// The last good read of the file, its text with LF breaks; a failed refresh keeps it.
    pub(super) disk: Option<WorkspaceFile>,
    /// The last read had CRLF line breaks only: a save writes them back.
    pub(super) crlf: bool,
    /// The error of the first read, shown while there is no text.
    error: Option<String>,
    pub(super) body: Option<Entity<FileEditorBody>>,
    pub(super) find: Option<Entity<EditorFind>>,
    blame: Entity<BlameMarks>,
    /// The lines that differ from the last commit, in the gutter (T-0402).
    pub(super) marks: Entity<GutterMarks>,
    pub(super) saving: bool,
    /// Numbers the reads and the writes: an answer that is not of the newest read is dropped.
    pub(super) reads: u64,
    /// A Markdown file shows rendered instead of the editor. Per open file, not stored.
    pub(super) rendered: bool,
    /// Made on the first Rendered pick.
    markdown: Option<RenderedMarkdown>,
    /// The line and column the cursor goes to once the text is there (Open in editor).
    pub(super) go_to: Option<(u32, Option<u32>)>,
    /// How many characters to select from there (a search match).
    pub(super) go_to_len: Option<u32>,
    /// The outline items around the caret, shown in the header; kept so a caret move redraws
    /// the header only when it changes.
    pub(super) symbol: Option<String>,
    /// The header's width after the last layout, for its narrow form.
    pub(super) header_width: Entity<Option<f32>>,
    focus: FocusHandle,
    pub(super) view_focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl FileEditor {
    pub fn new(
        dashboard: Entity<Dashboard>,
        task_id: String,
        path: String,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let store = DraftStore::global(cx);
        // Blame reads the file on disk, so it waits for unsaved edits to be saved.
        let draft_of = (store.clone(), task_id.clone(), path.clone());
        let blocked: Blocked = Box::new(move |cx| {
            let (store, task, path) = &draft_of;
            store.read(cx).file(task, path).is_some()
        });
        let blame = cx.new(|_| BlameMarks::new(Some(blocked)));
        let header_width = cx.new(|_| None);
        let subscriptions = vec![
            cx.observe(&store, |_, _, cx| cx.notify()),
            cx.observe(&header_width, |_, _, cx| cx.notify()),
            cx.subscribe(&blame, |this, _, failed: &BlameFailed, cx| {
                this.dashboard.update(cx, |dashboard, cx| {
                    dashboard.toast(&failed.0, ToastTone::Error, None, cx)
                });
            }),
        ];
        let mut editor = FileEditor {
            dashboard,
            task_id,
            path,
            store,
            disk: None,
            crlf: false,
            error: None,
            body: None,
            find: None,
            blame,
            marks: cx.new(|_| GutterMarks::default()),
            saving: false,
            reads: 0,
            rendered: false,
            markdown: None,
            go_to: None,
            go_to_len: None,
            symbol: None,
            header_width,
            focus: cx.focus_handle(),
            view_focus: cx.focus_handle().tab_stop(true),
            _subscriptions: subscriptions,
        };
        editor.refresh(cx);
        editor
    }

    pub fn task_id(&self) -> &str {
        &self.task_id
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    /// The text box, once the first text came, for the `--shot` states.
    pub fn body(&self) -> Option<&Entity<FileEditorBody>> {
        self.body.as_ref()
    }

    /// Annotate with Git Blame on, for the shots.
    pub fn annotate(&self, cx: &mut App) {
        self.blame.update(cx, |blame, cx| blame.annotate(cx));
    }

    fn name(&self) -> &str {
        split_path(&self.path).1
    }

    /// Rendered or Source, for a Markdown file. The shown part takes the focus: the hidden one
    /// is not drawn, so keys sent to it would reach no action (a click on the switch does not
    /// move the focus).
    pub fn set_rendered(&mut self, rendered: bool, window: &mut Window, cx: &mut Context<Self>) {
        let rendered = rendered && is_markdown(&self.path);
        if rendered == self.rendered {
            return;
        }
        if rendered {
            self.markdown
                .get_or_insert_with(|| RenderedMarkdown::new(cx))
                .mark();
        }
        self.rendered = rendered;
        match self.body.as_ref().filter(|_| !rendered) {
            Some(body) => window.focus(&body.read(cx).focus_handle(cx), cx),
            None => window.focus(&self.focus, cx),
        }
        cx.notify();
    }

    pub(super) fn draft(&self, cx: &App) -> Option<FileDraft> {
        self.draft_ref(cx).cloned()
    }

    /// The draft without a copy of its text, for what only looks at it.
    pub(super) fn draft_ref<'a>(&self, cx: &'a App) -> Option<&'a FileDraft> {
        self.store.read(cx).file(&self.task_id, &self.path)
    }

    /// Reads the file again; a new text goes into the editor when there is no draft.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.dashboard.read(cx).source().cloned() else {
            return;
        };
        let answer = source.read_workspace_file(&self.task_id, &self.path);
        self.reads += 1;
        let read = self.reads;
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            this.update(cx, |this, cx| match answer {
                Ok(file) => this.got(file, read, cx),
                Err(_) if this.reads != read => {}
                Err(error) if this.disk.is_none() => {
                    this.error = Some(reason(&error));
                    cx.notify();
                }
                Err(_) => {}
            })
            .ok();
        })
        .detach();
    }

    fn got(&mut self, mut file: WorkspaceFile, read: u64, cx: &mut Context<Self>) {
        // A newer read or a save is out: this answer shows the file as it was.
        if read != self.reads {
            return;
        }
        self.error = None;
        self.crlf = file.text.as_deref().is_some_and(is_crlf);
        // Kept as the editor holds it, so each edit compares with it as it is.
        if file.text.as_deref().is_some_and(|text| text.contains('\r')) {
            file.text = file
                .text
                .as_deref()
                .map(|text| editor_text(text).into_owned());
        }
        let shown = file.text.clone().filter(|_| notice_of(&file).is_none());
        match shown {
            // A draft stays; the banner shows when the version moved.
            Some(text) if self.draft_ref(cx).is_none() => {
                if let Some(body) = &self.body
                    && body.read(cx).text(cx) != text
                {
                    self.markdown.iter().for_each(RenderedMarkdown::mark);
                    body.update(cx, |body, cx| body.set_disk_text(&text, cx));
                    self.blame.update(cx, |blame, cx| blame.refresh(cx));
                }
            }
            Some(_) => {}
            None => {
                self.body = None;
                self.marks.update(cx, |marks, _| marks.detach());
            }
        }
        if let Some(body) = &self.body {
            let crlf = self.crlf;
            body.update(cx, |body, cx| body.set_crlf(crlf, cx));
        }
        self.disk = Some(file);
        self.refresh_marks(cx);
        cx.notify();
    }

    /// The body is made when the first text is there (it needs the window).
    fn ensure_body(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.body.is_some() {
            return;
        }
        let Some(file) = self.disk.as_ref().filter(|file| notice_of(file).is_none()) else {
            return;
        };
        let text = self
            .draft(cx)
            .map(|draft| draft.text)
            .or_else(|| file.text.clone())
            .unwrap_or_default();
        let disk_text = file.text.clone();
        let path = self.path.clone();
        let body = cx.new(|cx| FileEditorBody::new(&path, &text, window, cx));
        self._subscriptions
            .push(cx.subscribe(&body, |this, _, edited: &Edited, cx| {
                this.edited(&edited.0, cx)
            }));
        self._subscriptions.push(cx.subscribe_in(
            &body,
            window,
            |this, _, _: &GoToLineAsked, window, cx| this.go_to_line(window, cx),
        ));
        self._subscriptions.push(cx.subscribe_in(
            &body,
            window,
            |this, _, asked: &GoToDefinitionAsked, window, cx| {
                this.go_to_definition(Some(asked.0), window, cx)
            },
        ));
        self._subscriptions.push(cx.subscribe_in(
            &body,
            window,
            |this, _, asked: &HoverAsked, window, cx| this.hover_lookup(asked.0, window, cx),
        ));
        // The body redraws on each caret move; the header follows only when the symbol changes.
        self._subscriptions
            .push(cx.observe(&body, |this, body, cx| {
                let symbol = body.read(cx).view().symbol_at_caret(cx);
                if symbol != this.symbol {
                    this.symbol = symbol;
                    cx.notify();
                }
            }));
        let crlf = self.crlf;
        body.update(cx, |body, cx| body.set_crlf(crlf, cx));
        if let Some(source) = self.dashboard.read(cx).source().cloned() {
            let target = body.read(cx).view().clone();
            let file = (self.task_id.as_str(), self.path.as_str());
            let (view, from) = (target.clone(), source.clone());
            self.marks.update(cx, |marks, cx| {
                marks.attach(from, file, view, disk_text.as_deref(), cx)
            });
            let sides: Vec<(Rc<dyn BlameTarget>, ImageSide)> =
                vec![(Rc::new(target), ImageSide::Modified)];
            self.blame.update(cx, |blame, cx| {
                let scope = ChangeScope::Uncommitted;
                blame.attach(source, (&self.task_id, &self.path, scope), sides, cx)
            });
        }
        self.body = Some(body);
        // A new body may hold other text than the one the Rendered view took last.
        self.markdown.iter().for_each(RenderedMarkdown::mark);
    }

    /// The text after an edit. A text that came from disk equals the disk text: no draft.
    fn edited(&mut self, text: &str, cx: &mut Context<Self>) {
        self.markdown.iter().for_each(RenderedMarkdown::mark);
        self.marks.update(cx, |marks, cx| marks.edited(cx));
        let Some(disk) = self.disk.as_ref() else {
            return;
        };
        let draft = edit_draft(
            disk.text.as_deref().unwrap_or_default(),
            &disk.version,
            self.draft_ref(cx),
            text,
        );
        let (task, path) = (self.task_id.clone(), self.path.clone());
        self.store
            .update(cx, |store, cx| store.set_file(&task, &path, draft, cx));
    }

    pub(super) fn stale_now(&self, cx: &App) -> bool {
        is_stale(
            self.draft_ref(cx),
            self.disk.as_ref().map(|file| file.version.as_str()),
        )
    }

    fn set_draft(&mut self, draft: Option<FileDraft>, cx: &mut Context<Self>) {
        let (task, path) = (self.task_id.clone(), self.path.clone());
        self.store
            .update(cx, |store, cx| store.set_file(&task, &path, draft, cx));
    }

    /// Drops the draft and shows the text on disk.
    pub(super) fn reload(&mut self, cx: &mut Context<Self>) {
        self.markdown.iter().for_each(RenderedMarkdown::mark);
        self.set_draft(None, cx);
        let text = self.disk.as_ref().and_then(|file| file.text.clone());
        if let (Some(text), Some(body)) = (text, &self.body) {
            body.update(cx, |body, cx| body.set_disk_text(&text, cx));
        }
    }

    pub(super) fn keep_mine(&mut self, cx: &mut Context<Self>) {
        let (Some(draft), Some(disk)) = (self.draft(cx), self.disk.as_ref()) else {
            return;
        };
        let kept = keep_mine(&draft, &disk.version);
        self.set_draft(Some(kept), cx);
    }

    pub(super) fn revert(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity();
        Confirm::new(
            "Revert changes",
            revert_question(self.name()),
            "Revert",
            move |_, cx| this.update(cx, |this, cx| this.reload(cx)),
        )
        .open(window, cx);
    }

    pub(super) fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (task, path) = (self.task_id.clone(), self.path.clone());
        close_file_asking(self.dashboard.clone(), task, path, window, cx);
    }
}

/// The x of the header or of a tab: the file's tab closes. With a draft it asks first, and
/// Discard drops the draft.
pub fn close_file_asking(
    dashboard: Entity<Dashboard>,
    task_id: String,
    path: String,
    window: &mut Window,
    cx: &mut App,
) {
    let store = DraftStore::global(cx);
    let has_draft = store.read(cx).file(&task_id, &path).is_some();
    let question = close_question(split_path(&path).1);
    let close = move |cx: &mut App| {
        store.update(cx, |store, cx| store.set_file(&task_id, &path, None, cx));
        dashboard.update(cx, |dashboard, cx| {
            dashboard.close_file(&task_id, &path, cx)
        });
    };
    if !has_draft {
        close(cx);
        return;
    }
    Confirm::new("Close the file", question, "Discard", move |_, cx| {
        close(cx)
    })
    .open(window, cx);
}

impl Focusable for FileEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for FileEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ensure_body(window, cx);
        self.go_to_asked(window, cx);
        let stale = self.stale_now(cx);
        let root = v_flex()
            .id("file-editor")
            .key_context("NatamuxFileEditor")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &SaveFile, _, cx| this.save(cx)));
        self.with_editor_tools(root, cx)
            .size_full()
            .child(self.render_header(stale, cx))
            .children(self.find_bar().filter(|_| !self.rendered))
            .children(stale.then(|| self.render_banner(cx)))
            .child(self.render_body(window, cx))
    }
}

impl FileEditor {
    fn render_body(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(message) = self.error.as_ref().filter(|_| self.disk.is_none()) {
            return notice(message.clone(), Color::Error);
        }
        let Some(file) = self.disk.as_ref() else {
            return div()
                .flex_1()
                .child(SkeletonList::new(6, 28.))
                .into_any_element();
        };
        if let Some(text) = notice_of(file) {
            return notice(text.to_owned(), Color::Muted);
        }
        match &self.body {
            Some(body) if self.rendered => {
                let Some(markdown) = &self.markdown else {
                    return div().flex_1().into_any_element();
                };
                markdown.sync(|cx| body.read(cx).text(cx), cx);
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(markdown.doc.view(window, cx))
                    .into_any_element()
            }
            Some(body) => div()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(body.clone())
                .into_any_element(),
            None => div().flex_1().into_any_element(),
        }
    }
}

#[path = "file_editor_rendered.rs"]
mod rendered;
use rendered::{RenderedMarkdown, notice, notice_of};

#[cfg(test)]
#[path = "file_editor_tests.rs"]
mod tests;
