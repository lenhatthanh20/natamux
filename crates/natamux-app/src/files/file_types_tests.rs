#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;
use crate::files::file_icons::file_icon_name;

fn map(pairs: &[(&str, &str)]) -> Associations {
    pairs
        .iter()
        .map(|(from, to)| ((*from).to_owned(), (*to).to_owned()))
        .collect()
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|text| (*text).to_owned()).collect()
}

#[test]
fn a_phpx_file_given_to_php_is_php() {
    let types = map(&[("phpx", "PHP"), ("inc", "PHP")]);
    let path = "source/code/error/MailSender.phpx";
    assert_eq!(mapped_lang(path, &types).map(|lang| lang.name), Some("PHP"));
    assert_eq!(
        mapped_path(path, &types),
        "source/code/error/MailSender.php"
    );
    assert_eq!(file_icon_name(&mapped_path(path, &types), false), "php");
    assert_eq!(
        mapped_lang("a.INC", &types).map(|lang| lang.name),
        Some("PHP")
    );
    assert_eq!(mapped_path("Foo.PHPX", &types), "Foo.php");
    assert_eq!(mapped_path("a.b.phpx", &types), "a.b.php");
}

#[test]
fn without_a_mapping_a_phpx_file_has_no_language() {
    assert!(mapped_lang("MailSender.phpx", &[]).is_none());
    assert_eq!(file_icon_name("MailSender.phpx", false), "file");
}

#[test]
fn other_paths_stay_as_they_are() {
    let types = map(&[("phpx", "PHP")]);
    assert!(matches!(mapped_path("a.rs", &types), Cow::Borrowed("a.rs")));
    assert_eq!(
        mapped_lang("a.rs", &types).map(|lang| lang.name),
        Some("Rust")
    );
    assert_eq!(mapped_path(".phpx", &types), ".phpx");
    assert_eq!(
        mapped_path("dir.phpx/Makefile", &types),
        "dir.phpx/Makefile"
    );
    assert_eq!(mapped_path("phpx", &types), "phpx");
    // A language that is gone leaves the path alone.
    assert_eq!(mapped_path("a.phpx", &map(&[("phpx", "Cobol")])), "a.phpx");
}

#[test]
fn a_language_is_found_by_name_without_case() {
    assert_eq!(lang_named("php").map(|lang| lang.name), Some("PHP"));
    assert_eq!(lang_named("C#").map(|lang| lang.name), Some("C#"));
    assert!(lang_named("Cobol").is_none());
}

#[test]
fn the_picker_offers_file_languages_by_name() {
    let names: Vec<&str> = pickable_langs().iter().map(|lang| lang.name).collect();
    assert!(names.contains(&"PHP"));
    assert!(!names.contains(&"Regex"));
    assert!(!names.contains(&"JSDoc"));
    let mut sorted = names.clone();
    sorted.sort_by_key(|name| name.to_lowercase());
    assert_eq!(names, sorted);
}

#[test]
fn setting_extensions_replaces_the_language_s_own_and_moves_others() {
    let types = map(&[("phpx", "PHP"), ("tpl", "HTML")]);
    assert_eq!(extensions_of(&types, "PHP"), strings(&["phpx"]));
    let next = with_extensions(&types, "PHP", &strings(&["phpx", "inc", "tpl"]));
    assert_eq!(
        next,
        map(&[("phpx", "PHP"), ("inc", "PHP"), ("tpl", "PHP")])
    );
    assert_eq!(with_extensions(&next, "PHP", &[]), Vec::new());
}

#[test]
fn the_field_reads_extensions_split_by_commas_or_spaces() {
    assert_eq!(
        parse_extensions("phpx, .INC  tpl,"),
        Ok(strings(&["phpx", "inc", "tpl"]))
    );
    assert_eq!(parse_extensions("phpx phpx"), Ok(strings(&["phpx"])));
    assert_eq!(parse_extensions("  "), Ok(Vec::new()));
    // T-0441: an extension with a dot inside was kept and never matched a file.
    assert!(parse_extensions("blade.php").is_err());
    assert_eq!(format_extensions(&strings(&["phpx", "inc"])), "phpx, inc");
    assert_eq!(
        parse_extensions(&format_extensions(&strings(&["phpx", "inc"]))),
        Ok(strings(&["phpx", "inc"]))
    );
}

#[test]
fn a_wrong_extension_says_why() {
    assert_eq!(
        parse_extensions("phpx, *.inc"),
        Err("\u{201c}*.inc\u{201d}: give the extension only, as phpx".to_owned())
    );
    assert!(parse_extensions("a/b").is_err());
    assert!(parse_extensions("phpx=php").is_err());
}

#[test]
fn the_footnote_lists_every_extra_extension() {
    assert_eq!(
        summary(&map(&[("phpx", "PHP"), ("inc", "PHP")])),
        "Extra: .phpx \u{2192} PHP, .inc \u{2192} PHP"
    );
    assert!(summary(&[]).starts_with("No extra extensions yet"));
}

#[test]
fn the_types_param_joins_extension_and_language() {
    let map = vec![("phpx".into(), "PHP".into()), ("inc".into(), "PHP".into())];
    assert_eq!(types_text(&map), "phpx:PHP,inc:PHP");
    assert_eq!(types_text(&[]), "");
}
