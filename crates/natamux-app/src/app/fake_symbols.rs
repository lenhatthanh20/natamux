//! The fake's code index (T-0434): the names after `function`, `class`, `const` and the like in
//! the texts of a task's worktree. Enough for the shots and the flow tests; the daemon's index
//! reads real syntax trees.

use natamux_client::ClientError;
use natamux_proto::workspaces::symbols::{
    DefinitionQuery, IndexState, SymbolHit, SymbolList, Usage, UsageList, UsageQuery,
};

use super::{Answer, FakeDaemon};

thread_local! {
    /// The index requests this thread has sent. A flow test runs on one thread, so it can check
    /// that a lookup asked for nothing while the code index is off (T-0468).
    static ASKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// What `symbol_state` answers, and whether the switch's PUT fails; set by flow tests.
    static STATE: std::cell::Cell<&'static str> = const { std::cell::Cell::new("ready") };
    static INDEX_PUT_FAILS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub fn set_state(state: &'static str) {
    STATE.with(|cell| cell.set(state));
}

#[cfg(test)]
pub fn fail_index_put(fails: bool) {
    INDEX_PUT_FAILS.with(|cell| cell.set(fails));
}

fn count_ask() {
    ASKED.with(|asked| asked.set(asked.get() + 1));
}

#[cfg(test)]
pub fn asked() -> usize {
    ASKED.with(std::cell::Cell::get)
}

/// Hits the daemon's route would cap at.
const MAX_HITS: usize = 200;
/// A usages page ends after the file that brings it to this many.
const PAGE: usize = 100;

struct Found {
    name: String,
    kind: &'static str,
    row: u32,
    column: u32,
    text: String,
}

/// The definitions in `text`: one for each line that starts with a keyword and a name.
fn scan(text: &str) -> Vec<Found> {
    let mut found = Vec::new();
    for (row, line) in text.lines().enumerate() {
        let mut rest = line.trim_start();
        for skip in ["export ", "pub ", "async ", "default "] {
            rest = rest.strip_prefix(skip).unwrap_or(rest);
        }
        let Some((keyword, after)) = rest.split_once(' ') else {
            continue;
        };
        let kind = match keyword {
            "function" | "fn" | "def" => "function",
            "class" | "interface" | "type" | "struct" => "class",
            "const" => {
                if line.contains("=>") {
                    "function"
                } else {
                    "const"
                }
            }
            _ => continue,
        };
        let name: String = after
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        if name.is_empty() {
            continue;
        }
        let start = line.find(&format!("{keyword} {name}")).unwrap_or(0) + keyword.len() + 1;
        let end = start + name.len();
        found.push(Found {
            column: line[..start].chars().count() as u32,
            text: line[..end.min(line.len())].trim_start().to_owned(),
            name,
            kind,
            row: row as u32,
        });
    }
    found
}

/// The whole-word matches of the query's name in `text`, as the daemon's usages: lines that are
/// comments and the declaration itself are not usages. The fake knows no syntax, so a name in
/// a string counts.
fn usages_in(path: &str, text: &str, query: &UsageQuery) -> Vec<Usage> {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let mut found = Vec::new();
    for (row, line) in text.lines().enumerate() {
        let shown = line.trim_start();
        if shown.starts_with("//") || shown.starts_with('#') {
            continue;
        }
        let lead = line.chars().count() - shown.chars().count();
        for (at, _) in line.match_indices(&query.name) {
            let before = line[..at].chars().next_back();
            let after = line[at + query.name.len()..].chars().next();
            let column = line[..at].chars().count() as u32;
            let own = path == query.path && row as u32 == query.row && column == query.column;
            if word(before) || word(after) || own {
                continue;
            }
            let start = column - lead as u32;
            found.push(Usage {
                path: path.to_owned(),
                row: row as u32,
                column,
                line_text: shown.to_owned(),
                range: (start, start + query.name.chars().count() as u32),
            });
        }
    }
    found
}

fn fuzzy(name: &str, query: &str) -> bool {
    let mut name = name.chars().flat_map(char::to_lowercase);
    query
        .chars()
        .flat_map(char::to_lowercase)
        .all(|wanted| name.any(|c| c == wanted))
}

impl FakeDaemon {
    fn hits(&self, task_id: &str, keep: impl Fn(&str) -> bool) -> Answer<SymbolList> {
        let data = self.data();
        let mut hits = Vec::new();
        for (path, file) in data.worktree(task_id)? {
            // As the daemon: only the code languages it indexes, no Markdown notes.
            let indexed = natamux_syntax::languages::lang_for(path)
                .is_some_and(natamux_syntax::definitions::is_indexed);
            let Some(text) = file.text.as_ref().filter(|_| indexed) else {
                continue;
            };
            for found in scan(text).into_iter().filter(|found| keep(&found.name)) {
                hits.push(SymbolHit {
                    path: path.clone(),
                    row: found.row,
                    column: found.column,
                    text: found.text,
                    kind: found.kind.to_owned(),
                    container: None,
                    exact: false,
                    line: None,
                });
            }
        }
        let truncated = hits.len() > MAX_HITS;
        hits.truncate(MAX_HITS);
        Ok(SymbolList { hits, truncated })
    }

    pub fn definitions(&self, task_id: &str, query: &DefinitionQuery) -> Answer<SymbolList> {
        count_ask();
        let mut list = self.hits(task_id, |name| name == query.name)?;
        let one = list.hits.len() == 1;
        list.hits.iter_mut().for_each(|hit| hit.exact = one);
        Ok(list)
    }

    /// The usages of a name in the code files, a page of about 100 after `query.after`.
    pub fn usages(&self, task_id: &str, query: &UsageQuery) -> Answer<UsageList> {
        count_ask();
        let data = self.data();
        let mut files: Vec<(&String, &str)> = Vec::new();
        for (path, file) in data.worktree(task_id)? {
            let indexed = natamux_syntax::languages::lang_for(path)
                .is_some_and(natamux_syntax::definitions::is_indexed);
            let text = file.text.as_deref().filter(|_| indexed);
            if let Some(text) = text.filter(|_| path.as_str() > query.after.as_str()) {
                files.push((path, text));
            }
        }
        files.sort();
        let mut list = UsageList::default();
        for (index, (path, text)) in files.iter().enumerate() {
            list.usages.extend(usages_in(path, text, query));
            if list.usages.len() >= PAGE && index + 1 < files.len() {
                list.next = Some((*path).clone());
                break;
            }
        }
        Ok(list)
    }

    pub fn symbols(&self, task_id: &str, query: &str) -> Answer<SymbolList> {
        count_ask();
        if query.is_empty() {
            return Ok(SymbolList::default());
        }
        self.hits(task_id, |name| fuzzy(name, query))
    }

    /// The PUT of the code index switch.
    pub fn set_symbol_index(&self) -> Answer<()> {
        if INDEX_PUT_FAILS.with(std::cell::Cell::get) {
            return Err(ClientError::Status {
                status: 500,
                message: "The index switch failed.".to_owned(),
            });
        }
        Ok(())
    }

    pub fn symbol_state(&self, task_id: &str) -> Answer<IndexState> {
        count_ask();
        let files = self.data().worktree(task_id)?.len() as u64;
        Ok(IndexState {
            state: STATE.with(std::cell::Cell::get).into(),
            files,
            ..IndexState::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_names_after_keywords_with_their_place() {
        let found =
            scan("import x\n\nexport function checkout(a) {}\nexport const total = (a) => 1\n");
        let places: Vec<_> = found
            .iter()
            .map(|f| (f.name.as_str(), f.kind, f.row, f.column))
            .collect();
        assert_eq!(
            places,
            [
                ("checkout", "function", 2, 16),
                ("total", "function", 3, 13)
            ]
        );
    }

    fn query(name: &str) -> UsageQuery {
        UsageQuery {
            name: name.to_owned(),
            ..UsageQuery::default()
        }
    }

    #[test]
    fn usages_are_whole_words_outside_comments_with_the_name_marked() {
        let text = "// total is a sum\nconst a = total(1) + totals\n  return total\n";
        let found = usages_in("a.ts", text, &query("total"));
        let places: Vec<_> = found
            .iter()
            .map(|u| (u.row, u.column, u.range, u.line_text.as_str()))
            .collect();
        assert_eq!(
            places,
            [
                (1, 10, (10, 15), "const a = total(1) + totals"),
                (2, 9, (7, 12), "return total"),
            ]
        );
    }

    #[test]
    fn the_declaration_is_not_a_usage() {
        let text = "const total = 1\nuse(total)\n";
        let mut at = query("total");
        at.path = "a.ts".to_owned();
        at.column = 6;
        let found = usages_in("a.ts", text, &at);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].row, found[0].column), (1, 4));
        // Another file's row 0 column 6 is a usage.
        assert_eq!(usages_in("b.ts", text, &at).len(), 2);
    }

    #[test]
    fn the_fake_answers_usages_of_a_name_in_the_worktree() {
        let fake = FakeDaemon::default();
        let mut at = query("total");
        at.path = "src/cart.ts".to_owned();
        at.row = 2;
        at.column = 13;
        let list = fake.usages("T-0143", &at).unwrap();
        let places: Vec<_> = list
            .usages
            .iter()
            .map(|u| (u.path.as_str(), u.row))
            .collect();
        assert_eq!(
            places,
            [
                ("src/checkout.ts", 0),
                ("src/checkout.ts", 4),
                ("test/coupon.test.ts", 2)
            ]
        );
        assert!(list.next.is_none());
        at.after = "test/coupon.test.ts".to_owned();
        assert!(fake.usages("T-0143", &at).unwrap().usages.is_empty());
    }

    #[test]
    fn matches_names_as_a_subsequence_in_any_case() {
        assert!(fuzzy("roundMoney", "mon"));
        assert!(!fuzzy("total", "tl2"));
    }
}
