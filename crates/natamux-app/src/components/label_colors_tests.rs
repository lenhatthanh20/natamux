use super::*;
use crate::components::theme_contrast::{Rgba as Rgb8, ratio};

fn none() -> BTreeMap<String, usize> {
    BTreeMap::new()
}

#[test]
fn a_name_is_normalised_before_it_is_compared() {
    assert_eq!(label_key("  Needs   Review\t"), "needs review");
    assert_eq!(label_key("UI"), "ui");
    assert_eq!(label_key("   "), "");
}

#[test]
fn fan_out_labels_are_neutral() {
    assert!(is_neutral_label("tries-2"));
    assert!(is_neutral_label(" Tries-10 "));
    assert!(!is_neutral_label("tries"));
    assert!(!is_neutral_label("retries-2"));
}

#[test]
fn the_hash_is_fnv_1a_and_stays_the_same() {
    assert_eq!(fnv1a(""), 0x811c_9dc5);
    assert_eq!(fnv1a("a"), 0xe40c_292c);
    // Changing these moves every saved task to another colour.
    assert_eq!(palette_index("bug", &none()), 8);
    assert_eq!(palette_index("ui", &none()), 8);
    assert_eq!(palette_index("docs", &none()), 6);
    assert_eq!(palette_index("perf", &none()), 12);
    assert_eq!(palette_index("release", &none()), 11);
    assert_eq!(palette_index("hotfix", &none()), 9);
}

#[test]
fn implement_is_gold_and_review_is_silver() {
    assert_eq!(PALETTE_NAMES[palette_index("implement", &none())], "gold");
    assert_eq!(PALETTE_NAMES[palette_index("review", &none())], "silver");
}

#[test]
fn the_user_s_choice_wins_and_a_bad_index_is_ignored() {
    let overrides = BTreeMap::from([
        ("implement".to_owned(), 5),
        ("bug".to_owned(), 13),
        ("ui".to_owned(), 0),
    ]);
    assert_eq!(palette_index("implement", &overrides), 5);
    assert_eq!(palette_index("bug", &overrides), 8);
    assert_eq!(palette_index("ui", &overrides), 0);
    assert_eq!(palette_index("review", &overrides), 1);
}

#[test]
fn light_and_dark_sets_differ_and_wrap() {
    assert_ne!(palette_colors(0, false), palette_colors(0, true));
    let wrapped = palette_colors(PALETTE_LEN + 2, true);
    assert_eq!(wrapped, palette_colors(2, true));
}

fn rgb8(hex: u32) -> Rgb8 {
    let byte = |shift: u32| ((hex >> shift) & 0xff) as u8;
    Rgb8 {
        r: byte(16),
        g: byte(8),
        b: byte(0),
        a: 1.0,
    }
}

#[test]
fn every_set_reads_at_aa_contrast_in_both_looks() {
    for (look, table) in [("light", &LIGHT), ("dark", &DARK)] {
        for (name, set) in PALETTE_NAMES.iter().zip(table.iter()) {
            let contrast = ratio(rgb8(set.fg), rgb8(set.bg));
            assert!(contrast >= 4.5, "{look} {name}: {contrast:.2}");
        }
    }
}
