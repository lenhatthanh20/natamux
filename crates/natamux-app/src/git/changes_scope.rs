//! What the Changes tab compares the working tree with: the last commit (Uncommitted) or the
//! commit where the branch left its base (Whole branch). The switch is always in view with the
//! picked name on it, also over an empty list, an error or a read that runs. Commit, rollback,
//! the revert arrows and comments on the old side work against the last commit, so they are only
//! in Uncommitted.

use gpui::KeyDownEvent;
use natamux_client::ClientError;
use natamux_proto::workspaces::changes::ChangeScope;
use natamux_proto::workspaces::workspace::ChangeEntry;
use ui::prelude::*;

use super::{ChangesView, kept};
use crate::app::source::reason;
use crate::app::view_rules::DetailsView;
use crate::components::empty_state::EmptyState;
use crate::components::input_rules::{DialogKey, dialog_key, ring_step};
use crate::components::menu::press_of;
use crate::components::segmented::segment;
use crate::components::skeleton::{Loading, SkeletonList};
use crate::components::text_size::TREE_ROW_HEIGHT;
use crate::files::file_types::lang_of;
use crate::git::diff_rules::WIDE_FROM;
use crate::git::languages::Lang;
use crate::text_view::highlight::Highlights;

/// In the order of `ChangeScope::ALL`.
const SCOPE_LABELS: [&str; 2] = ["Uncommitted", "Whole branch"];

/// Why a key of Uncommitted does nothing in Whole branch.
pub(super) const ROLLBACK_OFF: &str = "Rollback works in Uncommitted only.";
pub(super) const OLD_SIDE_OFF: &str = "Comments on removed lines work in Uncommitted only.";

fn empty_text(scope: ChangeScope) -> &'static str {
    match scope {
        ChangeScope::Uncommitted => "The workspace matches its last commit.",
        ChangeScope::Branch => "The branch has no changes of its own.",
    }
}

impl ChangesView {
    /// The scope of the task on screen. Each task starts with Uncommitted.
    pub fn scope(&self) -> ChangeScope {
        match &self.task_id {
            Some(id) if self.whole_branch.contains(id) => ChangeScope::Branch,
            _ => ChangeScope::Uncommitted,
        }
    }

    pub(super) fn is_whole_branch(&self) -> bool {
        self.scope() == ChangeScope::Branch
    }

    pub fn set_scope(&mut self, scope: ChangeScope, cx: &mut Context<Self>) {
        let Some(id) = self.task_id.clone().filter(|_| self.scope() != scope) else {
            return;
        };
        match scope {
            ChangeScope::Uncommitted => self.whole_branch.remove(&id),
            ChangeScope::Branch => self.whole_branch.insert(id),
        };
        std::mem::swap(&mut self.list, &mut self.other);
        // The old side of every file differs, so nothing read for the other scope can show.
        self.kept = kept::Kept::default();
        (self.error, self.file, self.quote, self.sent) = (None, None, None, None);
        (self.prefetch, self._prefetch) = (None, None);
        self.diff.update(cx, |diff, _| diff.clear());
        self.blame.update(cx, |marks, _| marks.detach());
        let list = self.list.take();
        self.show_list(list, cx);
        self.refresh(cx);
    }

    /// The workspace's read of the whole branch. A failed one keeps the files and says why.
    pub fn set_branch_list(
        &mut self,
        task_id: &str,
        read: Result<Vec<ChangeEntry>, ClientError>,
        cx: &mut Context<Self>,
    ) {
        if self.task_id.as_deref() != Some(task_id) {
            return;
        }
        match read {
            Ok(list) if self.is_whole_branch() => self.show_list(Some(list), cx),
            Ok(list) => self.other = Some(list),
            Err(error) if self.is_whole_branch() => {
                self.error = Some(reason(&error));
                cx.notify();
            }
            Err(_) => {}
        }
    }

    /// Shows the list of the scope. A file that is gone gives its place to the first one.
    pub(super) fn show_list(&mut self, list: Option<Vec<ChangeEntry>>, cx: &mut Context<Self>) {
        if list.is_some() {
            self.error = None;
        }
        let picked_gone = self.picked.as_ref().is_some_and(|path| {
            list.as_ref()
                .is_some_and(|list| !list.iter().any(|entry| &entry.path == path))
        });
        if picked_gone {
            self.picked = None;
        }
        let changed = self.list != list;
        self.prefetch = self.prefetch.take().filter(|_| !changed);
        if changed {
            self.kept = kept::Kept::default();
        }
        if changed && let Some(list) = &list {
            // The colours of the listed files' languages are ready before a file is picked.
            let mut langs: Vec<&'static Lang> = Vec::new();
            for lang in list.iter().filter_map(|entry| lang_of(&entry.path, cx)) {
                if !langs.iter().any(|known| std::ptr::eq(*known, lang)) {
                    langs.push(lang);
                }
            }
            Highlights::compile_in_background(langs, cx);
        }
        self.list = list;
        if changed || self.file.is_none() {
            self.read_file(cx);
        }
        cx.notify();
    }

    /// Tab and Shift+Tab go round the switch and the file list. From anywhere else in the tab, as
    /// the diff or a text box, Tab goes to the switch and Shift+Tab to the file list.
    pub(super) fn on_tab(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let back = match dialog_key(press_of(&event.keystroke)) {
            Some(DialogKey::Next) => false,
            Some(DialogKey::Previous) => true,
            _ => return,
        };
        let mut ring = vec![&self.scope_focus];
        // The narrow layout has a picker in place of the list.
        let list_drawn = self.dashboard.read(cx).panel_shows(DetailsView::Changes)
            || self.width.read(cx).is_some_and(|width| width >= WIDE_FROM);
        if list_drawn && self.list.as_ref().is_some_and(|list| !list.is_empty()) {
            ring.push(&self.files_focus);
        }
        let current = ring.iter().position(|stop| stop.is_focused(window));
        if let Some(next) = ring_step(ring.len(), current, back) {
            window.focus(ring[next], cx);
        }
        cx.stop_propagation();
    }

    /// The bar with the switch, on top of the files. Files that stay after a failed read have the
    /// reason over them: they can be old.
    pub(super) fn render_scope(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let view = cx.weak_entity();
        let focus = self.scope_focus.clone();
        let selected = usize::from(self.is_whole_branch());
        let switch = segment(
            "changes-scope",
            &self.scope_focus,
            SCOPE_LABELS,
            selected,
            move |index, window, cx| {
                // A button keeps the focus where it was: the arrow keys go on from the click.
                window.focus(&focus, cx);
                if let Some(scope) = ChangeScope::ALL.get(index) {
                    view.update(cx, |view, cx| view.set_scope(*scope, cx)).ok();
                }
            },
        );
        let ring = self.scope_focus.is_focused(window).then(|| {
            div()
                .absolute()
                .top(px(-2.))
                .bottom(px(-2.))
                .left(px(-2.))
                .right(px(-2.))
                .rounded(px(6.))
                .border_2()
                .border_color(cx.theme().colors().border_focused)
        });
        let switch = div()
            .debug_selector(|| "changes-scope".into())
            .relative()
            .flex_none()
            .child(switch)
            .children(ring);
        let border = cx.theme().colors().border;
        let bar = h_flex()
            .h(rems_from_px(36.0_f32))
            .flex_none()
            .px_2()
            .border_b_1()
            .border_color(border)
            .child(switch);
        // Without a list the error takes the place of the files (`no_files`).
        let error = self.error.clone().filter(|_| self.list.is_some());
        v_flex().flex_none().child(bar).children(error.map(|error| {
            div()
                .debug_selector(|| "changes-scope-error".into())
                .px_2()
                .py_1()
                .border_b_1()
                .border_color(border)
                .child(Label::new(error).size(LabelSize::Small).color(Color::Error))
        }))
    }

    /// What shows in place of the files: why the read failed, the skeleton, or no changes. The
    /// ids differ, as main and the details panel can both draw it.
    pub(super) fn no_files(&self, loading: &'static str, empty: &'static str) -> Option<Div> {
        let Some(list) = self.list.as_ref() else {
            return Some(match self.error.clone() {
                Some(error) => div().p_4().child(Label::new(error).color(Color::Error)),
                None => {
                    let skeleton = SkeletonList::new(6, TREE_ROW_HEIGHT);
                    let loading = Loading::new(loading, true, skeleton);
                    div().flex_1().child(loading.content(div()))
                }
            });
        };
        list.is_empty().then(|| {
            let text = empty_text(self.scope());
            let state = EmptyState::new(empty, "file-diff", "No changes").body(text);
            v_flex().flex_1().w_full().justify_center().child(state)
        })
    }
}
