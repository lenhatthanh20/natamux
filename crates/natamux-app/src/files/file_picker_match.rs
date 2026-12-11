//! The char matcher of Go to File (T-0432): the chars of a word are found in a text in order,
//! case ignored, and chars at a word start (after `/ _ - . space`, or a capital after a small
//! letter) count more. Wildcards and `dir/name` words are handled by `match_word`.

use natamux_core::workspaces::file_mask::wildcard_match;

/// How a word matched a file: the score, whether it matched in the name (not only the folders),
/// and the char places in the path.
#[derive(Debug, PartialEq, Eq)]
pub struct Found {
    pub score: i32,
    pub in_name: bool,
    pub at: Vec<usize>,
}

fn is_separator(c: char) -> bool {
    matches!(c, '/' | '_' | '-' | '.' | ' ')
}

fn starts_word(chars: &[char], index: usize) -> bool {
    let Some(&c) = chars.get(index) else {
        return false;
    };
    match index.checked_sub(1).and_then(|before| chars.get(before)) {
        None => true,
        Some(&before) => is_separator(before) || (c.is_uppercase() && before.is_lowercase()),
    }
}

fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

/// The places of `query` (lower case) in `chars`; with `by_word` a later word start is taken
/// over a plain char that is not next to the one before.
fn pick(query: &[char], chars: &[char], lowered: &[char], by_word: bool) -> Option<Vec<usize>> {
    let mut at: Vec<usize> = Vec::with_capacity(query.len());
    let mut from = 0;
    for &wanted in query {
        let is_wanted = |index: &usize| lowered.get(*index) == Some(&wanted);
        let mut found = (from..lowered.len()).find(is_wanted)?;
        let next_to_last = at.last().map(|last| last + 1) == Some(found);
        if by_word && !next_to_last && !starts_word(chars, found) {
            found = (found + 1..lowered.len())
                .find(|i| is_wanted(i) && starts_word(chars, *i))
                .unwrap_or(found);
        }
        at.push(found);
        from = found + 1;
    }
    Some(at)
}

fn score(at: &[usize], chars: &[char]) -> i32 {
    let mut total = 0;
    for (n, &index) in at.iter().enumerate() {
        let last = n.checked_sub(1).and_then(|before| at.get(before));
        total += 1;
        if last.is_some_and(|last| last + 1 == index) {
            total += 3;
        }
        if starts_word(chars, index) {
            total += 2;
        }
    }
    total
}

/// The score and the char places of `query` (lower case) in `text`; None when a char is missing.
pub fn match_chars(query: &[char], text: &str) -> Option<(i32, Vec<usize>)> {
    let chars: Vec<char> = text.chars().collect();
    let lowered: Vec<char> = chars.iter().map(|c| lower(*c)).collect();
    let at =
        pick(query, &chars, &lowered, true).or_else(|| pick(query, &chars, &lowered, false))?;
    Some((score(&at, &chars), at))
}

/// Whether the chars of `word` (lower case, `/` left out) are in `path` in that order, as each
/// way of `match_word` needs: a cheap test with no allocation, so most paths of a large list are
/// left out before any `Vec` is made (nucleo's prefilter, T-0438 B-E8). A pattern always passes.
pub fn may_match(word: &str, path: &str) -> bool {
    if word.contains(['*', '?']) {
        return true;
    }
    let mut chars = path.chars().map(lower);
    word.chars()
        .filter(|c| *c != '/')
        .all(|wanted| chars.any(|c| c == wanted))
}

fn shifted(found: Option<(i32, Vec<usize>)>, by: usize) -> Option<(i32, Vec<usize>)> {
    found.map(|(score, at)| (score, at.into_iter().map(|index| index + by).collect()))
}

/// Matches one word (lower case) against a file: `folder` ends with `/` or is empty.
/// - With `*` or `?`: a pattern on the name, or on the path when the word has `/`.
/// - With `/`: the part before the last `/` in the folders, the rest in the name; else the whole
///   word as loose chars over the path.
/// - Else: loose chars in the name, or over the path.
pub fn match_word(word: &str, folder: &str, name: &str) -> Option<Found> {
    let folder_len = folder.chars().count();
    let has_slash = word.contains('/');
    if word.contains(['*', '?']) {
        let hit = if has_slash {
            wildcard_match(word, &format!("{folder}{name}"))
        } else {
            wildcard_match(word, name)
        };
        return hit.then_some(Found {
            score: 1,
            in_name: !has_slash,
            at: Vec::new(),
        });
    }
    let chars = |text: &str| text.chars().collect::<Vec<char>>();
    let in_name = |found: Option<(i32, Vec<usize>)>| {
        found.map(|(score, at)| Found {
            score,
            in_name: true,
            at,
        })
    };
    if let Some((dir, base)) = word.rsplit_once('/') {
        let dir = match_chars(&chars(dir), folder);
        let base = shifted(match_chars(&chars(base), name), folder_len);
        if let (Some((dir_score, mut at)), Some((base_score, base_at))) = (dir, base) {
            at.extend(base_at);
            return Some(Found {
                score: dir_score + base_score,
                in_name: true,
                at,
            });
        }
    } else if let Some(found) = in_name(shifted(match_chars(&chars(word), name), folder_len)) {
        return Some(found);
    }
    let (score, at) = match_chars(&chars(word), &format!("{folder}{name}"))?;
    Some(Found {
        score,
        in_name: false,
        at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(word: &str, folder: &str, name: &str) -> Option<Vec<usize>> {
        match_word(word, folder, name).map(|found| found.at)
    }

    #[test]
    fn chars_match_in_order_and_prefer_word_starts() {
        // `r` is taken in "rules", not in "picker".
        assert_eq!(at("fpr", "", "file_picker_rules.rs"), Some(vec![0, 5, 12]));
        assert_eq!(at("fe", "", "FileEditor.php"), Some(vec![0, 4]));
        assert_eq!(at("zzz", "", "main.rs"), None);
    }

    #[test]
    fn a_wildcard_is_a_pattern_not_loose_chars() {
        assert!(match_word("*.toml", "", "Cargo.toml").is_some());
        assert!(match_word("*.toml", "", "tomlx.rs").is_none());
        assert!(match_word("file_?icker*", "", "file_picker.rs").is_some());
        assert!(match_word("src/*.rs", "src/", "main.rs").is_some());
        assert!(match_word("lib/*.rs", "src/", "main.rs").is_none());
    }

    #[test]
    fn a_path_part_needs_folder_and_name() {
        let found = match_word("files/pick", "src/files/", "file_picker.rs");
        assert!(found.is_some_and(|found| found.in_name));
        // The loose fallback over the whole path is not a name match.
        let loose = match_word("src/pick", "src/files/", "file_picker.rs");
        assert!(loose.is_some());
        assert!(match_word("zzz/pick", "src/files/", "file_picker.rs").is_none());
    }

    /// T-0438 B-E8: the prefilter never drops a path that `match_word` matches.
    #[test]
    fn the_prefilter_keeps_every_match() {
        let paths = [
            ("src/files/", "file_picker.rs"),
            ("docs/editor/", "notes.md"),
            ("", "FileEditor.php"),
            ("app/Ünï/", "Straße.rs"),
        ];
        let words = "fpr files/pick src/pick editor fe zzz ü/str *.rs a/b/c notes.md pick/";
        for (folder, name) in paths {
            let path = format!("{folder}{name}");
            for word in words.split(' ') {
                if match_word(word, folder, name).is_some() {
                    assert!(may_match(word, &path), "{word} in {path}");
                }
            }
        }
        assert!(!may_match("zzz", "src/main.rs"));
        assert!(!may_match("nim", "src/main.rs"));
        assert!(may_match("s/main", "src/main.rs"));
    }

    #[test]
    fn a_match_only_in_the_folders_is_not_a_name_match() {
        let found = match_word("editor", "docs/editor/", "notes.md");
        assert!(found.is_some_and(|found| !found.in_name));
    }
}
