//! The Languages group of Settings > Editor (T-0428), as PhpStorm's File Types: pick a language,
//! then type its extra extensions (`phpx` for PHP) (`files/file_types.rs`). The field saves on
//! Enter or when it loses focus, as the terminal font fields; a wrong text is not saved and the
//! row says why.

use gpui::{ClickEvent, Entity, FocusHandle, Focusable, KeyDownEvent, Pixels, Point, Subscription};
use ui::{ContextMenu, prelude::*};

use super::dashboard::Dashboard;
use super::settings_view::SettingsView;
use crate::components::form::{SettingsInput, text_editor};
use crate::components::menu::{MenuLayer, pick_entry};
use crate::files::file_types::{
    extensions_of, format_extensions, parse_extensions, pickable_langs, with_extensions,
};
use crate::stages::stage_fields_view::{SELECT_WIDTH, select};
use crate::text_view::text_box::{TextBox, TextEvent};

/// The language the group opens on: the one the owner asked for first (T-0428).
const FIRST_LANG: &str = "PHP";
/// The built-in suffixes the help line shows at most.
const SHOWN_SUFFIXES: usize = 6;

pub struct FileTypesRows {
    dashboard: Entity<Dashboard>,
    /// The picked language, by name.
    lang: &'static str,
    pub field: TextBox,
    pick_focus: FocusHandle,
    _typing: Subscription,
}

impl FileTypesRows {
    pub fn new(
        dashboard: Entity<Dashboard>,
        window: &mut Window,
        cx: &mut Context<SettingsView>,
    ) -> Self {
        let field = text_editor("phpx, inc", None, window, cx);
        let typing = field.subscribe(cx, |view, _, event, cx| match event {
            TextEvent::Edited => cx.notify(),
            TextEvent::Blurred => view.file_types.apply(cx),
            TextEvent::GoToDefinition(_) | TextEvent::HoverLookup(_) => {}
        });
        let rows = Self {
            dashboard,
            lang: FIRST_LANG,
            field,
            pick_focus: cx.focus_handle().tab_stop(true),
            _typing: typing,
        };
        rows.show_saved(window, cx);
        rows
    }

    /// Fills the field with the picked language's saved extensions.
    pub fn show_saved(&self, window: &mut Window, cx: &mut App) {
        let map = &self.dashboard.read(cx).view().file_associations;
        let text = format_extensions(&extensions_of(map, self.lang));
        self.field.set_text(text, window, cx);
    }

    /// Picks `lang`: what was typed for the last one is saved first.
    fn pick(&mut self, lang: &'static str, window: &mut Window, cx: &mut Context<SettingsView>) {
        self.apply(cx);
        self.lang = lang;
        self.show_saved(window, cx);
        cx.notify();
    }

    /// Why the typed text is wrong, for the row's error line.
    pub fn error(&self, cx: &App) -> Option<String> {
        parse_extensions(&self.field.text(cx)).err()
    }

    /// Saves the typed extensions for the picked language, unless the text is wrong or nothing
    /// changed.
    pub fn apply(&self, cx: &mut Context<SettingsView>) {
        let Ok(extensions) = parse_extensions(&self.field.text(cx)) else {
            cx.notify();
            return;
        };
        let map = &self.dashboard.read(cx).view().file_associations;
        let next = with_extensions(map, self.lang, &extensions);
        if &next == map {
            return;
        }
        self.dashboard.update(cx, |dashboard, cx| {
            dashboard.set_file_associations(next, cx)
        });
    }

    /// The tab stops of the group, in the order drawn.
    pub fn stops(&self, cx: &App) -> Vec<FocusHandle> {
        vec![self.pick_focus.clone(), self.field.focus_handle(cx)]
    }

    pub fn pick_stop(&self) -> FocusHandle {
        self.pick_focus.clone()
    }

    pub fn field_stop(&self, cx: &App) -> FocusHandle {
        self.field.focus_handle(cx)
    }

    /// The Extensions row's help: the language's own extensions.
    pub fn built_in(&self) -> String {
        let Some(lang) = pickable_langs()
            .into_iter()
            .find(|lang| lang.name == self.lang)
        else {
            return String::new();
        };
        let mut shown: Vec<&str> = lang
            .suffixes
            .iter()
            .take(SHOWN_SUFFIXES)
            .map(|suffix| suffix.trim_start_matches('.'))
            .collect();
        if lang.suffixes.len() > SHOWN_SUFFIXES {
            shown.push("\u{2026}");
        }
        format!("Built in: {}", shown.join(", "))
    }

    /// The language select: a menu of the languages.
    pub fn pick_control(&self, cx: &mut Context<SettingsView>) -> AnyElement {
        let view = cx.entity();
        let button = select("settings-language", self.lang)
            .track_focus(&self.pick_focus)
            .on_click(move |event: &ClickEvent, window, cx| {
                // At the pointer for a mouse click, under the button for Enter or Space.
                open_menu(&view, event.position(), window, cx)
            });
        div()
            .flex_none()
            .w(rems_from_px(SELECT_WIDTH))
            .child(button)
            .into_any_element()
    }

    pub fn field_control(&self, cx: &mut Context<SettingsView>) -> AnyElement {
        let invalid = self.error(cx).is_some();
        div()
            .flex_none()
            .on_key_down(cx.listener(on_enter))
            .child(SettingsInput::new(&self.field).width(220.).invalid(invalid))
            .into_any_element()
    }
}

fn open_menu(
    view: &Entity<SettingsView>,
    position: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let current = view.read(cx).file_types.lang;
    let view = view.clone();
    let menu = ContextMenu::build(window, cx, move |menu, _, _| {
        pickable_langs().into_iter().fold(menu, |menu, lang| {
            let view = view.clone();
            let name = lang.name;
            let checked = name == current;
            let entry = pick_entry(name, "file-code", checked);
            menu.item(entry.handler(move |window, cx| {
                view.update(cx, |view, cx| view.file_types.pick(name, window, cx))
            }))
        })
    });
    MenuLayer::open(menu, position, window, cx);
}

fn on_enter(
    view: &mut SettingsView,
    event: &KeyDownEvent,
    _: &mut Window,
    cx: &mut Context<SettingsView>,
) {
    let keys = &event.keystroke;
    if keys.key == "enter" && !keys.modifiers.modified() {
        view.file_types.apply(cx);
    }
}

#[cfg(test)]
#[path = "settings_file_types_tests.rs"]
mod tests;
