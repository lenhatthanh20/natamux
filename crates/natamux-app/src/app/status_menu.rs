//! The macOS menu bar item (T-0484): the Natamux mark alone (the Dock badge has the count), and
//! a native menu of the tasks that need the user, run or have unseen results (`status_menu_rules.rs`).
//! GPUI has no API for it, so this calls AppKit. AppKit calls back with no `App`, so a pick goes
//! through a channel that `window.rs` reads. Other systems build a no-op.

#[cfg(not(target_os = "macos"))]
use futures::channel::mpsc::UnboundedReceiver;

#[cfg(not(target_os = "macos"))]
use super::status_menu_rules::MenuModel;

/// What the user picked in the menu.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Task(String),
    /// Open Natamux, and "N more…".
    Open,
    NewTask,
    Settings,
    Quit,
}

// The tag of each row. A task row keeps its task id on the item itself, so a menu left open
// across a rebuild still opens the task it shows.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const TASK: isize = 0;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const OPEN: isize = -1;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const NEW_TASK: isize = -2;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const SETTINGS: isize = -3;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const QUIT: isize = -4;

/// The pick of a row's tag and the task id the row holds. None for an unknown tag or a task
/// row without an id.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn pick_of(tag: isize, id: Option<String>) -> Option<Pick> {
    match tag {
        TASK => id.map(Pick::Task),
        OPEN => Some(Pick::Open),
        NEW_TASK => Some(Pick::NewTask),
        SETTINGS => Some(Pick::Settings),
        QUIT => Some(Pick::Quit),
        _ => None,
    }
}

#[cfg(target_os = "macos")]
pub use mac::StatusMenu;

#[cfg(not(target_os = "macos"))]
#[derive(Default)]
pub struct StatusMenu;

#[cfg(not(target_os = "macos"))]
impl StatusMenu {
    /// The menu and the receiver of its picks; elsewhere nothing is ever picked.
    pub fn new() -> (Self, UnboundedReceiver<Pick>) {
        let (_, picks) = futures::channel::mpsc::unbounded();
        (StatusMenu, picks)
    }

    pub fn show(&mut self, _model: &MenuModel) {}

    pub fn hide(&mut self) {}

    pub fn is_shown(&self) -> bool {
        false
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{
        AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
    };
    use objc2_app_kit::{
        NSColor, NSFont, NSForegroundColorAttributeName, NSImage, NSMenu, NSMenuItem,
        NSMutableParagraphStyle, NSParagraphStyleAttributeName, NSStatusBar, NSStatusItem,
        NSTextAlignment, NSTextTab, NSVariableStatusItemLength,
    };
    use objc2_foundation::{
        NSArray, NSAttributedString, NSData, NSDictionary, NSMutableAttributedString, NSObject,
        NSObjectProtocol, NSSize, NSString,
    };

    use super::{NEW_TASK, OPEN, Pick, QUIT, SETTINGS, TASK, pick_of};
    use crate::app::status_menu_rules::{MenuModel, MenuRow, more_text};

    /// The mark from `site/public/icon.svg`, at 2x of 18 pt.
    const MARK: &[u8] = include_bytes!("../../assets/icons/menu-bar/mark@2x.png");
    /// Where the stage name ends in a task row, in points from the row's text start.
    const STAGE_TAB: f64 = 340.;

    pub struct TargetIvars {
        picks: UnboundedSender<Pick>,
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "NatamuxStatusMenuTarget"]
        #[ivars = TargetIvars]
        struct Target;

        unsafe impl NSObjectProtocol for Target {}

        impl Target {
            #[unsafe(method(pick:))]
            fn pick(&self, sender: &NSMenuItem) {
                // SAFETY: only `build_menu` sets it, always to an NSString.
                #[allow(unused_unsafe)]
                let held = unsafe { sender.representedObject() };
                let id = held
                    .as_deref()
                    .and_then(|held| held.downcast_ref::<NSString>())
                    .map(NSString::to_string);
                let pick = pick_of(sender.tag(), id);
                if let Some(pick) = pick {
                    // The receiver ends only with the window, and then nothing is left to open.
                    self.ivars().picks.unbounded_send(pick).ok();
                }
            }
        }
    );

    impl Target {
        fn new(picks: UnboundedSender<Pick>, mtm: MainThreadMarker) -> Retained<Self> {
            let this = mtm.alloc::<Self>().set_ivars(TargetIvars { picks });
            unsafe { msg_send![super(this), init] }
        }
    }

    pub struct StatusMenu {
        /// None off the main thread (a test), where AppKit must not be called.
        target: Option<Retained<Target>>,
        item: Option<Retained<NSStatusItem>>,
        /// The model last drawn, so an unchanged list costs nothing.
        shown: Option<MenuModel>,
    }

    impl StatusMenu {
        pub fn new() -> (Self, UnboundedReceiver<Pick>) {
            let (send, picks) = unbounded();
            let target = MainThreadMarker::new().map(|mtm| Target::new(send, mtm));
            let menu = StatusMenu {
                target,
                item: None,
                shown: None,
            };
            (menu, picks)
        }

        /// Adds the item when it is not there, then draws the model when it changed.
        pub fn show(&mut self, model: &MenuModel) {
            let (Some(mtm), Some(target)) = (MainThreadMarker::new(), self.target.clone()) else {
                return;
            };
            if self.item.is_none() {
                self.item = Some(new_item(mtm));
                self.shown = None;
            }
            if self.shown.as_ref() == Some(model) {
                return;
            }
            if let Some(item) = &self.item {
                if let Some(button) = item.button(mtm) {
                    button.setToolTip(Some(&NSString::from_str(&model.header_text())));
                }
                item.setMenu(Some(&build_menu(model, &target, mtm)));
            }
            self.shown = Some(model.clone());
        }

        pub fn is_shown(&self) -> bool {
            self.item.is_some()
        }

        /// Takes the item out of the menu bar.
        pub fn hide(&mut self) {
            if let Some(item) = self.item.take() {
                NSStatusBar::systemStatusBar().removeStatusItem(&item);
            }
            self.shown = None;
        }
    }

    impl Drop for StatusMenu {
        fn drop(&mut self) {
            self.hide();
        }
    }

    fn new_item(mtm: MainThreadMarker) -> Retained<NSStatusItem> {
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        if let Some(button) = item.button(mtm) {
            let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(MARK));
            if let Some(image) = image {
                image.setSize(NSSize::new(18., 18.));
                // macOS tints a template for the light, dark and highlighted bar.
                image.setTemplate(true);
                button.setImage(Some(&image));
            }
        }
        item
    }

    fn build_menu(model: &MenuModel, target: &Target, mtm: MainThreadMarker) -> Retained<NSMenu> {
        let menu = NSMenu::new(mtm);
        menu.setAutoenablesItems(false);
        menu.addItem(&disabled(&model.header_text(), mtm));
        for section in &model.sections {
            menu.addItem(&NSMenuItem::separatorItem(mtm));
            menu.addItem(&disabled(section.section.title(), mtm));
            for row in &section.rows {
                let item = action(&row.title, TASK, "", target, mtm);
                let id: &AnyObject = &NSString::from_str(&row.id);
                // SAFETY: an NSString, which `Target::pick` reads back.
                #[allow(unused_unsafe)]
                unsafe {
                    item.setRepresentedObject(Some(id));
                }
                item.setAttributedTitle(Some(&row_title(row)));
                menu.addItem(&item);
            }
            if section.more > 0 {
                menu.addItem(&action(&more_text(section.more), OPEN, "", target, mtm));
            }
        }
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        menu.addItem(&action("Open Natamux", OPEN, "o", target, mtm));
        menu.addItem(&action("New Task\u{2026}", NEW_TASK, "n", target, mtm));
        menu.addItem(&action("Settings\u{2026}", SETTINGS, ",", target, mtm));
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        menu.addItem(&action("Quit Natamux", QUIT, "q", target, mtm));
        menu
    }

    fn disabled(title: &str, mtm: MainThreadMarker) -> Retained<NSMenuItem> {
        let item = NSMenuItem::new(mtm);
        item.setTitle(&NSString::from_str(title));
        item.setEnabled(false);
        item
    }

    /// A row that sends `tag` to the target; `key` with Command, or none when empty.
    fn action(
        title: &str,
        tag: isize,
        key: &str,
        target: &Target,
        mtm: MainThreadMarker,
    ) -> Retained<NSMenuItem> {
        let item = NSMenuItem::new(mtm);
        item.setTitle(&NSString::from_str(title));
        item.setKeyEquivalent(&NSString::from_str(key));
        item.setTag(tag);
        item.setEnabled(true);
        let target: &AnyObject = target;
        // SAFETY: `Target` answers `pick:`, and `StatusMenu` keeps it alive while the menu is
        // shown (a menu item holds its target weakly).
        unsafe {
            item.setTarget(Some(target));
            item.setAction(Some(sel!(pick:)));
        }
        item
    }

    /// "● title<tab>stage": the dot in the state's colour, the stage grey and right-aligned.
    fn row_title(row: &MenuRow) -> Retained<NSAttributedString> {
        let channel = |shift: u32| f64::from((row.color >> shift) & 0xff) / 255.;
        let dot =
            NSColor::colorWithSRGBRed_green_blue_alpha(channel(16), channel(8), channel(0), 1.);
        let tab = unsafe {
            NSTextTab::initWithTextAlignment_location_options(
                NSTextTab::alloc(),
                NSTextAlignment::Right,
                STAGE_TAB,
                &NSDictionary::new(),
            )
        };
        let style = NSMutableParagraphStyle::new();
        style.setTabStops(Some(&NSArray::from_retained_slice(&[tab])));
        let font = NSFont::menuFontOfSize(0.);
        let text = NSMutableAttributedString::new();
        let stage = format!("\t{}", row.stage);
        for (part, color) in [
            ("\u{25cf} ", dot),
            (row.title.as_str(), NSColor::labelColor()),
            (stage.as_str(), NSColor::secondaryLabelColor()),
        ] {
            text.appendAttributedString(&styled(part, &color, &style, &font));
        }
        Retained::into_super(text)
    }

    fn styled(
        part: &str,
        color: &NSColor,
        style: &NSMutableParagraphStyle,
        font: &NSFont,
    ) -> Retained<NSAttributedString> {
        use objc2_app_kit::NSFontAttributeName;

        // SAFETY: AppKit's attribute name statics are set before main runs.
        let keys = unsafe {
            [
                NSForegroundColorAttributeName,
                NSParagraphStyleAttributeName,
                NSFontAttributeName,
            ]
        };
        let values: [&AnyObject; 3] = [color, style, font];
        let attributes = NSDictionary::from_slices(&keys, &values);
        // SAFETY: each value has the type its key asks for.
        unsafe { NSAttributedString::new_with_attributes(&NSString::from_str(part), &attributes) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::status_menu_rules::MenuModel;

    #[test]
    fn a_tag_picks_its_row() {
        let id = || Some("T-2".to_owned());
        assert_eq!(pick_of(OPEN, None), Some(Pick::Open));
        assert_eq!(pick_of(NEW_TASK, None), Some(Pick::NewTask));
        assert_eq!(pick_of(SETTINGS, None), Some(Pick::Settings));
        assert_eq!(pick_of(QUIT, None), Some(Pick::Quit));
        assert_eq!(pick_of(-9, id()), None);
        assert_eq!(pick_of(TASK, None), None);
    }

    /// Regression (review rev 1): a task row's pick depends only on the id the row holds, never
    /// on a list a later rebuild replaces.
    #[test]
    fn a_task_row_opens_the_id_it_holds() {
        assert_eq!(
            pick_of(TASK, Some("T-2".to_owned())),
            Some(Pick::Task("T-2".to_owned()))
        );
        assert_eq!(
            pick_of(TASK, Some("T-1".to_owned())),
            Some(Pick::Task("T-1".to_owned()))
        );
    }

    #[test]
    fn shows_nothing_off_the_main_thread() {
        let (mut menu, _picks) = StatusMenu::new();
        menu.show(&MenuModel::default());
        menu.hide();
    }
}
