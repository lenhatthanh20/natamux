#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;
use crate::languages::lang_for;

fn members(text: &str) -> Vec<Member> {
    let lang = lang_for("a.php").unwrap();
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&(lang.grammar)()).unwrap();
    let tree = parser.parse(text, None).unwrap();
    php_members(&tree, text)
}

fn shape(found: &[Member]) -> Vec<(&str, bool, Option<&str>)> {
    found
        .iter()
        .map(|member| {
            (
                member.name.as_str(),
                member.property,
                member.container.as_deref(),
            )
        })
        .collect()
}

#[test]
fn properties_with_their_class() {
    let found = members(
        "<?php\nclass A {\n  private Repo $repo, $other;\n  public static $count = 0;\n}\ntrait T { protected $x; }\n",
    );
    assert_eq!(
        shape(&found),
        [
            ("repo", true, Some("A")),
            ("other", true, Some("A")),
            ("count", true, Some("A")),
            ("x", true, Some("T")),
        ]
    );
    assert_eq!(found[0].text, "private Repo $repo");
}

#[test]
fn name_starts_after_the_dollar() {
    let text = "<?php\nclass A { public $abc; }\n";
    let found = members(text);
    assert_eq!(&text[found[0].start..found[0].start + 3], "abc");
}

#[test]
fn promoted_parameters() {
    let found = members(
        "<?php\nclass A {\n  public function __construct(private Repo $repo, int $plain, public readonly string $name = 'x') {}\n}\n",
    );
    assert_eq!(
        shape(&found),
        [("repo", true, Some("A")), ("name", true, Some("A"))]
    );
}

#[test]
fn constants_cases_and_defines() {
    let found = members(
        "<?php\nconst TOP = 1, OTHER = 2;\ndefine('LEGACY', 3);\nclass A { const LIMIT = 4; }\nenum Suit { case Hearts; }\n",
    );
    assert_eq!(
        shape(&found),
        [
            ("TOP", false, None),
            ("OTHER", false, None),
            ("LEGACY", false, None),
            ("LIMIT", false, Some("A")),
            ("Hearts", false, Some("Suit")),
        ]
    );
    assert_eq!(found[2].text, "define('LEGACY')");
}

#[test]
fn define_needs_a_plain_string() {
    let found = members(
        "<?php\ndefine($name, 1);\ndefine(\"A$b\", 2);\ndefine('', 3);\ndefine(NAME, 4);\n",
    );
    assert!(found.is_empty());
}

#[test]
fn define_inside_a_condition_counts() {
    let found = members("<?php\nif (!defined('X')) {\n  define('X', 1);\n}\n");
    assert_eq!(shape(&found), [("X", false, None)]);
}
