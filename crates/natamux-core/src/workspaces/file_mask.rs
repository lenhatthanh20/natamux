//! The file mask of the search in files (T-0432), as in `*.php, !*Test.php`: patterns split by
//! commas, `*` for any run of chars and `?` for one, matched on the file name with the case
//! ignored. A pattern that starts with `!` shuts files out.

/// Whether `text` matches `pattern`, where `*` is any run of chars and `?` is one char. The case
/// is ignored.
pub fn wildcard_match(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().flat_map(char::to_lowercase).collect();
    let text: Vec<char> = text.chars().flat_map(char::to_lowercase).collect();
    let (mut p, mut t) = (0, 0);
    // The last `*` seen and the place in the text it is tried from next.
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == text[t]) {
            p += 1;
            t += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some((p, t));
            p += 1;
        } else if let Some((at, from)) = star {
            p = at + 1;
            t = from + 1;
            star = Some((at, from + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|c| *c == '*')
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileMask {
    include: Vec<String>,
    exclude: Vec<String>,
}

impl FileMask {
    pub fn parse(mask: &str) -> Self {
        let mut out = Self::default();
        for pattern in mask.split(',').map(str::trim) {
            if let Some(shut) = pattern.strip_prefix('!') {
                let shut = shut.trim();
                if !shut.is_empty() {
                    out.exclude.push(shut.to_owned());
                }
            } else if !pattern.is_empty() {
                out.include.push(pattern.to_owned());
            }
        }
        out
    }

    /// Whether a file with this name (no folders) is searched.
    pub fn passes(&self, name: &str) -> bool {
        let hit = |patterns: &[String]| patterns.iter().any(|p| wildcard_match(p, name));
        !hit(&self.exclude) && (self.include.is_empty() || hit(&self.include))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_star_is_any_run_and_a_question_mark_one_char() {
        assert!(wildcard_match("*.rs", "main.rs"));
        assert!(wildcard_match("*.RS", "main.rs"));
        assert!(!wildcard_match("*.rs", "main.rsx"));
        assert!(wildcard_match("file_*_rules.rs", "file_picker_rules.rs"));
        assert!(wildcard_match("rule?.rs", "rules.rs"));
        assert!(!wildcard_match("rule?.rs", "rule.rs"));
        assert!(wildcard_match("*", ""));
        assert!(wildcard_match("a*b*c", "aXbXbXc"));
        assert!(!wildcard_match("a*b*c", "aXbXb"));
    }

    #[test]
    fn a_mask_takes_and_shuts_out_files() {
        let mask = FileMask::parse("*.rs, !*_tests.rs");
        assert!(mask.passes("search.rs"));
        assert!(!mask.passes("search_tests.rs"));
        assert!(!mask.passes("readme.md"));
        let only_out = FileMask::parse("!*.md");
        assert!(only_out.passes("a.rs"));
        assert!(!only_out.passes("a.md"));
        let empty = FileMask::parse(" , ");
        assert!(empty.passes("anything"));
        assert_eq!(FileMask::parse("!"), FileMask::default());
    }
}
