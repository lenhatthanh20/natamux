#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use natamux_daemon::projects::settings_parse::parse_text;
use natamux_proto::stages::pipeline_rules::pipeline_issues;

/// Checks each json block of `page` as a whole settings file, and gives their number.
fn check_examples(page: &str) -> usize {
    let page = page.replace('\r', "");
    let examples: Vec<&str> = page
        .split("```json")
        .skip(1)
        .map(|block| block.split_once('\n').unwrap().1)
        .map(|block| block.split_once("\n```").unwrap().0)
        .collect();
    for (index, example) in examples.iter().enumerate() {
        let parsed = parse_text(example)
            .unwrap_or_else(|error| panic!("Example {}: {error}", index + 1));
        let issues = pipeline_issues(&parsed.settings.stages);
        assert!(issues.is_empty(), "Example {}: {issues:?}", index + 1);
    }
    examples.len()
}

#[test]
fn published_use_case_settings_pass_the_daemon_parser() {
    let page = include_str!("../../../site/src/content/docs/docs/guides/use-cases.mdx");
    assert!(
        check_examples(page) >= 4,
        "Publish four complete settings files"
    );
}

#[test]
fn the_settings_agents_learn_from_the_skill_pass_the_daemon_parser() {
    let page =
        include_str!("../../../plugins/natamux/skills/natamux-task/references/config.md");
    assert_eq!(check_examples(page), 3);
}

#[test]
fn a_settings_file_with_a_byte_order_mark_parses() {
    assert!(parse_text("\u{feff}{}").is_ok());
}
