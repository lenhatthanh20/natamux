use super::{
    TAG_BORDER, TAG_HEIGHT, TAG_ICON, TAG_ICON_GAP, TAG_MAX_WIDTH, TAG_PAD, TAG_PAD_LEFT,
    TAG_RADIUS, TAG_TEXT,
};

/// The source of `StateChip::render`, so the look can be checked without a window.
fn state_chip_render() -> &'static str {
    let source = include_str!("chips.rs");
    let start = source
        .find("impl RenderOnce for StateChip")
        .expect("render");
    let rest = &source[start..];
    let end = rest.find("\n}\n").expect("end of render");
    &rest[..end]
}

#[test]
fn a_state_chip_is_grey_with_the_state_colour_only_in_its_dot() {
    // The owner found the filled state pills ugly (T-0169).
    let render = state_chip_render();
    assert!(render.contains(".bg(colors.element_background)"));
    assert!(render.contains(".border_color(colors.border_variant)"));
    assert!(render.contains(".color(Color::Muted)"));
    assert!(!render.contains("Color::Custom"), "state-coloured text");
    assert_eq!(
        render.matches("state_colors(").count(),
        1,
        "one state colour"
    );
    assert!(render.contains(".bg(dot)"));
}

/// The source of one function of chips.rs, up to the next item.
fn source_of(start: &str) -> &'static str {
    let source = include_str!("chips.rs");
    let at = source.find(start).expect("function");
    let rest = &source[at..];
    let end = rest.find("\n}\n").expect("end of function");
    &rest[..end]
}

#[test]
fn a_label_tag_is_a_filled_tag_with_a_line_and_an_icon() {
    // Option G, picked by the owner (T-0475).
    let tag = source_of("pub fn label_tag(");
    assert!(tag.contains(".bg(colors.bg)"));
    assert!(tag.contains(".border_1()"));
    assert!(tag.contains(".border_color(colors.border)"));
    assert!(tag.contains(".rounded(rems_from_px(TAG_RADIUS))"));
    assert!(!tag.contains("rounded_full"), "no pill");
    assert!(tag.contains("tag_icon(colors.fg)"));
    assert!(!tag.contains("colors.dot"), "no dot inside the tag");
    assert!(tag.contains("Color::Custom(colors.fg)"));
    assert!(!tag.contains("FontWeight"), "the name is regular weight");
    assert!(tag.contains(".truncate()"));
    // "Tries of T-0002", not `tries-t-0002` (ui-spec copy rule); label_fit measures the same text.
    assert!(tag.contains("label_text(&label_key(name))"));
    assert!(include_str!("label_fit.rs").contains("label_text(&label_key(name))"));
    assert!(tag.contains(".max_w(rems_from_px(TAG_MAX_WIDTH))"));
    assert!(tag.contains(".pl(rems_from_px(TAG_PAD_LEFT))"));
    assert!(tag.contains(".pr(rems_from_px(TAG_PAD))"));
    assert!(tag.contains(".gap(rems_from_px(TAG_ICON_GAP))"));
    let icon = source_of("pub fn tag_icon(");
    assert!(icon.contains("icon_path(\"tag\")"));
    assert!(icon.contains("IconSize::XSmall"));
    assert!(icon.contains("fg.opacity(0.75)"));
    assert_eq!(
        (TAG_HEIGHT, TAG_MAX_WIDTH, TAG_TEXT, TAG_PAD, TAG_PAD_LEFT),
        (18.0, 112.0, 12.0, 6.0, 5.0)
    );
    assert_eq!(
        (TAG_RADIUS, TAG_ICON, TAG_ICON_GAP, TAG_BORDER),
        (5.0, 12.0, 4.0, 2.0)
    );
}

#[test]
fn a_more_tag_is_an_outline_with_a_tooltip() {
    let more = source_of("pub fn more_tag(");
    assert!(more.contains(".border_1()"));
    assert!(more.contains(".rounded(rems_from_px(TAG_RADIUS))"));
    assert!(more.contains("TAG_TEXT"));
    assert!(!more.contains(".bg("), "an outline only, never filled");
    assert!(more.contains("Color::Muted"));
    assert!(more.contains("Tooltip::text"));
}

#[test]
fn every_label_place_draws_the_label_tag() {
    // Owner rule (T-0475): one look for labels everywhere, no dot and no grey chip.
    let picker = include_str!("../tasks/label_picker_parts.rs");
    assert!(picker.contains("label_tag(&name, false, cx)"));
    assert!(picker.contains("tag_icon(colors.fg)"));
    assert!(picker.contains("if ringed { colors.fg } else { colors.border }"));
    assert!(picker.contains(".rounded(rems_from_px(TAG_RADIUS))"));
    let filter = include_str!("../tasks/label_filter.rs");
    assert!(filter.contains("label_tag(name, false, cx)"));
    // In a block the tag stretched to its max width (CI shot of the menu).
    assert!(filter.contains("h_flex().flex_1().min_w_0().child(match name {"));
    let details = include_str!("../tasks/details_tab.rs");
    assert!(details.contains("label_tag(label, false, cx)"));
    let import = include_str!("../projects/issue_import.rs");
    assert!(import.contains("label_tag(label, false, cx)"));
    for source in [picker, filter, details, import] {
        assert!(!source.contains("label_colors(&name, cx).dot"));
        assert!(!source.contains("label_chip(label"));
    }
    assert!(!filter.contains(".dot"));
}
