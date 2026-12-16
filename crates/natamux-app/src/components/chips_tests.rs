use super::{TAG_HEIGHT, TAG_MAX_WIDTH, TAG_PAD, TAG_TEXT};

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
fn a_label_tag_is_a_filled_pill_without_a_border_or_dot() {
    let tag = source_of("pub fn label_tag(");
    assert!(tag.contains(".bg(colors.bg)"));
    assert!(
        !tag.contains("colors.dot"),
        "the spec drops the dot inside the tag"
    );
    assert!(tag.contains("Color::Custom(colors.fg)"));
    assert!(tag.contains(".truncate()"));
    assert!(tag.contains(".max_w(rems_from_px(TAG_MAX_WIDTH))"));
    assert!(!tag.contains("border"), "the spec drops the tag border");
    assert_eq!(
        (TAG_HEIGHT, TAG_MAX_WIDTH, TAG_TEXT, TAG_PAD),
        (18.0, 112.0, 11.0, 7.0)
    );
}

#[test]
fn a_more_tag_is_an_outline_with_a_tooltip() {
    let more = source_of("pub fn more_tag(");
    assert!(more.contains(".border_1()"));
    assert!(!more.contains(".bg("), "an outline only, never filled");
    assert!(more.contains("Color::Muted"));
    assert!(more.contains("Tooltip::text"));
}
