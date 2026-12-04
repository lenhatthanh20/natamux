//! The find bar of the diff and the editor tab (Mod+F, T-0316), built as the terminal's
//! (`terminals/terminal_find.rs`): it searches the text of one editor as the user types, flips
//! Match case or Use regular expression, or the text changes. Matches are drawn with the theme's
//! search colours; Enter and Shift+Enter select the next or the previous one, starting after the
//! cursor; Esc closes the bar and gives the keyboard back to the editor.
//!
//! On a text that can be edited (the editor tab) the bar has a second row, Replace (T-0402):
//! Enter in its field replaces the match and goes to the next one, Mod+Enter replaces them all.

use std::ops::Range;
use std::rc::Rc;

use gpui::{ClickEvent, Entity, EventEmitter, FocusHandle, Focusable, KeyContext, Subscription};
use ui::{Tooltip, prelude::*};

use super::code_target::FindTarget;
use super::editor_find_rules::{
    FindOptions, count_label, find_ranges, first_after, replace_edits, step_match,
};
use crate::app::commands_editor::EDITOR_FIND;
use crate::app::shortcuts::{Back, FindNext, FindPrevious, ReplaceAll};
use crate::components::button_style::action_button;
use crate::components::chips::tip_with_keys;
use crate::components::form::text_editor;
use crate::terminals::pane_header::icon_button;
use crate::text::minimal::Edit;
use crate::text_view::text_box::{TextBox, TextEvent};

/// The bar closed: its owner drops it.
pub struct FindClosed;

pub struct EditorFind {
    /// The text searched: the focused side of the diff, or the editor tab's.
    target: Rc<dyn FindTarget>,
    field: TextBox,
    /// The Replace field: only on a text that can be edited.
    replace: Option<TextBox>,
    /// The Replace row shows.
    replacing: bool,
    options: FindOptions,
    invalid: bool,
    matches: Vec<Range<usize>>,
    active: Option<usize>,
    /// The first match after the cursor, where Enter goes first.
    first: usize,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<FindClosed> for EditorFind {}

impl EditorFind {
    /// A bar on `target`. A selection within one line becomes the term.
    pub fn new(target: Rc<dyn FindTarget>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = text_editor("Find", None, window, cx);
        let picked = target.one_line_selection(cx);
        if let Some(picked) = picked {
            field.set_text(picked, window, cx);
        }
        let replace = target
            .writable(cx)
            .then(|| text_editor("Replace", None, window, cx));
        let this = cx.weak_entity();
        let subscriptions = vec![
            field.subscribe(cx, |find, _, event, cx| {
                if event == TextEvent::Edited {
                    find.run(cx);
                }
            }),
            target.on_edited(
                Box::new(move |cx: &mut App| {
                    this.update(cx, |find, cx| find.run(cx)).ok();
                }),
                cx,
            ),
        ];
        let mut find = EditorFind {
            target,
            field,
            replace,
            replacing: false,
            options: FindOptions::default(),
            invalid: false,
            matches: Vec::new(),
            active: None,
            first: 0,
            _subscriptions: subscriptions,
        };
        find.run(cx);
        find
    }

    pub fn target(&self) -> &Rc<dyn FindTarget> {
        &self.target
    }

    /// Mod+F again selects the term, as the terminal's bar does.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.field.select_all(window, cx);
        window.focus(&self.field.focus_handle(cx), cx);
    }

    /// Types a term, as the user would: the find shots.
    pub fn set_term(&mut self, term: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.field.set_text(term, window, cx);
    }

    fn term(&self, cx: &App) -> String {
        self.field.text(cx)
    }

    /// The Replace row, on a text that can be edited (Mod+Alt+F, or the bar's chevron).
    pub fn show_replace(&mut self, cx: &mut Context<Self>) {
        if self.replace.is_some() {
            self.replacing = true;
            cx.notify();
        }
    }

    /// Types a replace text, as the user would: the replace shot.
    pub fn set_replace(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.show_replace(cx);
        if let Some(replace) = &self.replace {
            replace.set_text(text, window, cx);
        }
    }

    fn run(&mut self, cx: &mut Context<Self>) {
        let term = self.term(cx);
        let options = self.options;
        let mut found = Ok(Vec::new());
        self.target.read_text(cx, &mut |text: &str| {
            found = find_ranges(text, &term, options);
        });
        self.invalid = found.is_err();
        let matches = found.unwrap_or_default();
        self.first = first_after(&matches, self.target.caret(cx));
        // The same matches keep the active one: the editor tells of an edit one effect late, so
        // this also runs after Replace has gone to the next match.
        if matches != self.matches {
            self.active = None;
        }
        self.matches = matches;
        self.draw(cx);
    }

    /// The edits of Replace (`only` one match) or Replace all, with the text of the Replace
    /// field. None while the row is hidden.
    fn edits(&self, only: Option<&Range<usize>>, cx: &App) -> Option<Vec<Edit>> {
        let with = self.replace.as_ref().filter(|_| self.replacing)?.text(cx);
        let term = self.term(cx);
        let options = self.options;
        let mut edits = Vec::new();
        self.target.read_text(cx, &mut |text: &str| {
            edits = replace_edits(text, &term, options, &with, only).unwrap_or_default();
        });
        Some(edits)
    }

    /// Replaces the active match, or the first one after the cursor, then goes to the next.
    fn replace_one(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.active.unwrap_or(self.first);
        let Some(range) = self.matches.get(at).cloned() else {
            return;
        };
        let Some(edit) = self
            .edits(Some(&range), cx)
            .and_then(|edits| edits.into_iter().next())
        else {
            return;
        };
        let caret = edit.range.start + edit.text.len();
        self.target.replace(&[edit], Some(caret), cx);
        self.run(cx);
        self.active = None;
        self.step(true, window, cx);
    }

    /// One undo step for all of them.
    fn replace_all(&mut self, cx: &mut Context<Self>) {
        let Some(edits) = self.edits(None, cx) else {
            return;
        };
        self.target.replace(&edits, None, cx);
        self.run(cx);
    }

    fn on_replace_all(&mut self, _: &ReplaceAll, _: &mut Window, cx: &mut Context<Self>) {
        self.replace_all(cx);
    }

    /// The keyboard is in the Replace field.
    fn in_replace(&self, window: &Window, cx: &App) -> bool {
        self.replacing
            && self
                .replace
                .as_ref()
                .is_some_and(|replace| replace.is_focused(window, cx))
    }

    /// The matches in the theme's search colour, the active one stronger.
    fn draw(&mut self, cx: &mut Context<Self>) {
        self.target.show_matches(&self.matches, self.active, cx);
        cx.notify();
    }

    fn step(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(next) = step_match(self.active, self.first, self.matches.len(), forward) else {
            return;
        };
        self.active = Some(next);
        let range = self.matches[next].clone();
        self.target.select(range, window, cx);
        self.draw(cx);
    }

    fn next(&mut self, _: &FindNext, window: &mut Window, cx: &mut Context<Self>) {
        if self.in_replace(window, cx) {
            self.replace_one(window, cx);
        } else {
            self.step(true, window, cx);
        }
    }

    fn previous(&mut self, _: &FindPrevious, window: &mut Window, cx: &mut Context<Self>) {
        self.step(false, window, cx);
    }

    fn close(&mut self, _: &Back, window: &mut Window, cx: &mut Context<Self>) {
        self.shut(window, cx);
    }

    /// Takes the matches away; the searched editor gets the keyboard back.
    pub fn shut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.clear(cx);
        window.focus(&self.target.focus_handle(cx), cx);
        cx.emit(FindClosed);
    }

    /// The matches go, without moving the focus: another bar replaces this one.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.target.clear_matches(cx);
    }

    fn toggle(&mut self, switch: Switch, cx: &mut Context<Self>) {
        let options = &mut self.options;
        match switch {
            Switch::Case => options.match_case = !options.match_case,
            Switch::Word => options.whole_word = !options.whole_word,
            Switch::Regex => options.regex = !options.regex,
        }
        self.run(cx);
    }

    /// The Replace row: the field, Replace and Replace all. Both are off with nothing to replace.
    fn replace_row(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let replace = self.replace.clone().filter(|_| self.replacing)?;
        let colors = cx.theme().colors();
        let off = self.invalid || self.matches.is_empty();
        Some(
            h_flex()
                .w_full()
                .gap_1()
                // Under the find field: past the chevron.
                .pl(px(26.))
                .child(
                    h_flex()
                        .flex_1()
                        .max_w(px(360.))
                        .h(px(24.))
                        .px_1p5()
                        .rounded_sm()
                        .border_1()
                        .border_color(colors.border)
                        .bg(colors.editor_background)
                        .child(div().flex_1().min_w_0().child(replace)),
                )
                .child(
                    action_button("editor-replace-one", "Replace")
                        .label_size(LabelSize::Small)
                        .disabled(off)
                        .tooltip(tip_with_keys("Replace this match", "Enter"))
                        .on_click(cx.listener(|find, _: &ClickEvent, window, cx| {
                            find.replace_one(window, cx)
                        })),
                )
                .child(
                    action_button("editor-replace-all", "Replace all")
                        .label_size(LabelSize::Small)
                        .disabled(off)
                        .tooltip(tip_with_keys("Replace every match", "Mod+Enter"))
                        .on_click(cx.listener(|find, _: &ClickEvent, _, cx| find.replace_all(cx))),
                )
                .into_any_element(),
        )
    }
}

/// The switches of the bar.
#[derive(Clone, Copy)]
enum Switch {
    Case,
    Word,
    Regex,
}

impl Focusable for EditorFind {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.field.focus_handle(cx)
    }
}

impl EditorFind {
    /// Shows or hides the Replace row, where the text can be edited.
    fn chevron(&self, cx: &Context<Self>) -> Option<AnyElement> {
        self.replace.as_ref()?;
        let icon = if self.replacing {
            "chevron-down"
        } else {
            "chevron-right"
        };
        Some(
            icon_button("editor-find-replace", icon)
                .tooltip(Tooltip::text("Replace"))
                .on_click(cx.listener(|find, _: &ClickEvent, _, cx| {
                    find.replacing = !find.replacing;
                    cx.notify();
                }))
                .into_any_element(),
        )
    }

    /// The find field, with the count of the matches at its right.
    fn field_box(&self, cx: &Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let results = Some((self.active, self.matches.len()));
        let count = count_label(&self.term(cx), results, self.invalid);
        h_flex()
            .flex_1()
            .max_w(px(360.))
            .h(px(24.))
            .px_1p5()
            .gap_1()
            .rounded_sm()
            .border_1()
            .border_color(colors.border)
            .bg(colors.editor_background)
            .child(div().flex_1().min_w_0().child(self.field.clone()))
            .child(
                Label::new(count)
                    .size(LabelSize::XSmall)
                    .color(Color::Muted)
                    .single_line(),
            )
            .into_any_element()
    }

    /// Match case, Match whole word and Use regular expression.
    fn switches(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let options = self.options;
        let case = ("editor-find-case", "case-sensitive", "Match case");
        let word = ("editor-find-word", "whole-word", "Match whole word");
        let regex = ("editor-find-regex", "regex", "Use regular expression");
        [
            (case, options.match_case, Switch::Case),
            (word, options.whole_word, Switch::Word),
            (regex, options.regex, Switch::Regex),
        ]
        .into_iter()
        .map(|((id, icon, tip), on, switch)| {
            icon_button(id, icon)
                .toggle_state(on)
                .tooltip(Tooltip::text(tip))
                .on_click(cx.listener(move |find, _: &ClickEvent, _, cx| find.toggle(switch, cx)))
                .into_any_element()
        })
        .collect()
    }

    /// Previous match, Next match and Close find.
    fn steps(cx: &Context<Self>) -> Vec<AnyElement> {
        let step = |id: &'static str, icon: &str, tip: &'static str, keys: &str, forward: bool| {
            icon_button(id, icon)
                .tooltip(tip_with_keys(tip, keys))
                .on_click(cx.listener(move |find, _: &ClickEvent, window, cx| {
                    find.step(forward, window, cx)
                }))
                .into_any_element()
        };
        let previous = "editor-find-previous";
        vec![
            step(
                previous,
                "chevron-up",
                "Previous match",
                "Shift+Enter",
                false,
            ),
            step(
                "editor-find-next",
                "chevron-down",
                "Next match",
                "Enter",
                true,
            ),
            icon_button("editor-find-close", "x")
                .tooltip(tip_with_keys("Close find", "Escape"))
                .on_click(cx.listener(|find, _: &ClickEvent, window, cx| find.shut(window, cx)))
                .into_any_element(),
        ]
    }
}

impl Render for EditorFind {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut context = KeyContext::new_with_defaults();
        context.add(EDITOR_FIND);
        let bar = h_flex()
            .w_full()
            .gap_1()
            .children(self.chevron(cx))
            .child(self.field_box(cx))
            .children(self.switches(cx))
            .children(Self::steps(cx));
        v_flex()
            .key_context(context)
            .on_action(cx.listener(Self::next))
            .on_action(cx.listener(Self::previous))
            .on_action(cx.listener(Self::close))
            .on_action(cx.listener(Self::on_replace_all))
            .flex_none()
            .w_full()
            .gap_1()
            .px_3()
            .py_1()
            .border_b_1()
            .border_color(cx.theme().colors().border)
            .child(bar)
            .children(self.replace_row(cx))
    }
}

/// Mod+F in a view with editors: the bar on `target` takes the focus again, or a new bar
/// replaces the one on another editor. The owner keeps the bar in `slot` and drops it on close.
/// `replace` also shows the Replace row, where the text can be edited.
pub fn open_editor_find<V: 'static>(
    slot: &mut Option<Entity<EditorFind>>,
    target: Rc<dyn FindTarget>,
    replace: bool,
    window: &mut Window,
    cx: &mut Context<V>,
    on_close: fn(&mut V) -> &mut Option<Entity<EditorFind>>,
) {
    if let Some(open) = slot
        .as_ref()
        .filter(|open| open.read(cx).target().id() == target.id())
    {
        open.update(cx, |find, cx| {
            if replace {
                find.show_replace(cx);
            }
            find.focus(window, cx);
        });
        return;
    }
    if let Some(old) = slot.take() {
        old.update(cx, |find, cx| find.clear(cx));
    }
    let find = cx.new(|cx| EditorFind::new(target, window, cx));
    cx.subscribe(&find, move |owner, _, _: &FindClosed, cx| {
        *on_close(owner) = None;
        cx.notify();
    })
    .detach();
    find.update(cx, |find, cx| {
        if replace {
            find.show_replace(cx);
        }
        find.focus(window, cx);
    });
    *slot = Some(find);
    cx.notify();
}
