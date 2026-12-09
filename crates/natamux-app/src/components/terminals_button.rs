//! The **Terminals** button at the end of the toolbar of a screen that covers the terminals in
//! main (Changes, Docs, the open file; T-0183): it shows the terminals again, as Esc does.

use ui::{ButtonLike, prelude::*};

use super::button_style::{button_icon, key_hint, quiet_button};
use super::chips::tip_with_keys;

/// The caller adds the click, which shows the terminals (`Dashboard::pick_tab(Terminal)`).
pub fn terminals_button(id: impl Into<ElementId>) -> Button {
    quiet_button(id, "Terminals")
        .label_size(LabelSize::Small)
        .start_icon(button_icon("terminal"))
        .key_binding(key_hint("escape", false))
}

/// The narrow form: the icon only, the name and key in the tooltip.
pub fn terminals_icon_button(id: impl Into<ElementId>) -> ButtonLike {
    ButtonLike::new(id)
        .width(rems_from_px(24.0_f32))
        .aria_label("Terminals")
        .tooltip(tip_with_keys("Terminals", "escape"))
        .child(button_icon("terminal"))
}
