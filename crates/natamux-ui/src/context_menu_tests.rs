use super::*;

fn rows() -> Vec<Row> {
    // 0 heading, 1 line, 2 entry, 3 entry that is off, 4 text, 5 entry, 6 line.
    vec![
        Row::Heading("Head".into()),
        Row::Line,
        Row::Entry(ContextMenuEntry::new("First")),
        Row::Entry(ContextMenuEntry::new("Off").disabled(true)),
        Row::Text("Note".into()),
        Row::Entry(ContextMenuEntry::new("Last")),
        Row::Line,
    ]
}

#[test]
fn down_skips_rows_that_cannot_be_picked_and_wraps() {
    let rows = rows();
    assert_eq!(row_below(&rows, None), Some(2));
    assert_eq!(row_below(&rows, Some(2)), Some(5));
    assert_eq!(row_below(&rows, Some(5)), Some(2));
}

#[test]
fn up_skips_rows_that_cannot_be_picked_and_wraps() {
    let rows = rows();
    assert_eq!(row_above(&rows, None), Some(5));
    assert_eq!(row_above(&rows, Some(5)), Some(2));
    assert_eq!(row_above(&rows, Some(2)), Some(5));
}

#[test]
fn a_menu_with_no_pickable_row_picks_nothing() {
    let rows = [Row::Line, Row::Heading("Head".into())];
    assert_eq!(row_below(&rows, None), None);
    assert_eq!(row_above(&rows, Some(1)), None);
}

#[test]
fn only_a_checked_entry_that_is_on_counts_as_checked() {
    let on = Row::Entry(ContextMenuEntry::new("On").toggleable(IconPosition::Start, true));
    let off = Row::Entry(ContextMenuEntry::new("Off").toggleable(IconPosition::Start, false));
    assert!(on.checked());
    assert!(!off.checked());
    assert!(!Row::Line.checked());
}

const ON_ACCENT: Color = Color::Custom(gpui::Hsla {
    h: 0.,
    s: 0.,
    l: 1.,
    a: 1.,
});

#[test]
fn a_lit_entry_draws_everything_on_the_accent() {
    let lit = look::entry_tones(false, false, Some(Color::Error), true, ON_ACCENT);
    assert_eq!(
        lit,
        look::Tones {
            label: ON_ACCENT,
            icon: ON_ACCENT,
            keys: ON_ACCENT,
        }
    );
}

#[test]
fn a_resting_entry_keeps_its_own_colours() {
    let plain = look::entry_tones(false, false, Some(Color::Muted), false, ON_ACCENT);
    assert_eq!(plain.label, Color::Default);
    assert_eq!(plain.icon, Color::Muted);
    assert_eq!(plain.keys, Color::Muted);
    let danger = look::entry_tones(false, false, Some(Color::Error), false, ON_ACCENT);
    assert_eq!((danger.label, danger.icon), (Color::Error, Color::Error));
    let toggle = look::entry_tones(false, true, None, false, ON_ACCENT);
    assert_eq!(toggle.icon, Color::Accent);
}

#[test]
fn an_entry_that_is_off_never_lights() {
    let off = look::entry_tones(true, false, Some(Color::Error), true, ON_ACCENT);
    assert_eq!(off.label, Color::Disabled);
    assert_eq!(off.keys, Color::Disabled);
}

#[test]
fn the_pointer_lights_the_row_it_is_over() {
    assert_eq!(look::next_hovered(None, 2, true), Some(2));
    assert_eq!(look::next_hovered(Some(2), 5, true), Some(5));
    // Leaving the old row after entering the new one keeps the new one.
    assert_eq!(look::next_hovered(Some(5), 2, false), Some(5));
    assert_eq!(look::next_hovered(Some(5), 5, false), None);
}

#[test]
fn a_toggle_with_its_own_icon_shows_the_icon_first_and_the_mark_last() {
    assert_eq!(
        look::mark_side(IconPosition::Start, true),
        IconPosition::End
    );
    assert_eq!(
        look::mark_side(IconPosition::Start, false),
        IconPosition::Start
    );
    assert_eq!(look::mark_side(IconPosition::End, false), IconPosition::End);
}

#[test]
fn only_long_menus_of_uniform_rows_use_the_virtual_list() {
    let entries = |n: usize| -> Vec<Row> {
        (0..n)
            .map(|ix| Row::Entry(ContextMenuEntry::new(format!("Row {ix}"))))
            .collect()
    };
    assert!(!virtual_rows::is_virtual(&entries(
        virtual_rows::VIRTUAL_OVER
    )));
    assert!(virtual_rows::is_virtual(&entries(
        virtual_rows::VIRTUAL_OVER + 1
    )));
    let mut mixed = entries(virtual_rows::VIRTUAL_OVER + 1);
    mixed.push(Row::Line);
    assert!(!virtual_rows::is_virtual(&mixed));
}

#[test]
fn the_virtual_list_measures_the_row_with_the_longest_label() {
    let rows = vec![
        Row::Entry(ContextMenuEntry::new("Ab")),
        Row::Entry(ContextMenuEntry::new("Abcdef")),
        Row::Entry(ContextMenuEntry::new("Abc")),
    ];
    assert_eq!(virtual_rows::widest(&rows), 1);
}

/// T-0441: a checked entry that is off was "picked" on open, so nothing was picked at all.
#[test]
fn a_menu_opens_on_its_checked_row_only_when_that_row_can_be_picked() {
    let on = |off| {
        Row::Entry(
            ContextMenuEntry::new("On")
                .toggleable(IconPosition::Start, true)
                .disabled(off),
        )
    };
    let first = || Row::Entry(ContextMenuEntry::new("First"));
    assert_eq!(row_on_open(&[first(), on(false)]), Some(1));
    assert_eq!(row_on_open(&[first(), on(true)]), Some(0));
    assert_eq!(row_on_open(&[Row::Line]), None);
}

/// T-0441: a custom row under the pointer and the key's row were both lit, and Enter ran the
/// key's row.
#[test]
fn the_pointer_on_a_row_takes_the_pick_of_the_keys() {
    assert_eq!(look::pick_after_hover(Some(2), true), None);
    assert_eq!(look::pick_after_hover(Some(2), false), Some(2));
    assert_eq!(look::pick_after_hover(None, true), None);
}

/// T-0447: menu text is 13 px and keys 12 px (ui-spec 4.13), and app rows get the same size.
#[test]
fn menu_rows_use_13_px_text_and_12_px_keys() {
    use crate::label::LabelSize;
    use crate::spacing::rems_from_px;
    assert_eq!(look::label_size(), LabelSize::Custom(rems_from_px(13_f32)));
    assert_eq!(ContextMenu::label_size(), look::label_size());
    assert_eq!(look::key_size(), rems_from_px(12_f32));
}
