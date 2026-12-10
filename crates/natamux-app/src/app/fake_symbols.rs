//! The fake's code index (T-0434): the names after `function`, `class`, `const` and the like in
//! the texts of a task's worktree. Enough for the shots and the flow tests; the daemon's index
//! reads real syntax trees.

use natamux_proto::workspaces::symbols::{DefinitionQuery, IndexState, SymbolHit, SymbolList};

use super::{Answer, FakeDaemon};

/// Hits the daemon's route would cap at.
const MAX_HITS: usize = 200;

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
                });
            }
        }
        let truncated = hits.len() > MAX_HITS;
        hits.truncate(MAX_HITS);
        Ok(SymbolList { hits, truncated })
    }

    pub fn definitions(&self, task_id: &str, query: &DefinitionQuery) -> Answer<SymbolList> {
        let mut list = self.hits(task_id, |name| name == query.name)?;
        let one = list.hits.len() == 1;
        list.hits.iter_mut().for_each(|hit| hit.exact = one);
        Ok(list)
    }

    pub fn symbols(&self, task_id: &str, query: &str) -> Answer<SymbolList> {
        if query.is_empty() {
            return Ok(SymbolList::default());
        }
        self.hits(task_id, |name| fuzzy(name, query))
    }

    pub fn symbol_state(&self, task_id: &str) -> Answer<IndexState> {
        let files = self.data().worktree(task_id)?.len() as u64;
        Ok(IndexState {
            state: "ready".into(),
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

    #[test]
    fn matches_names_as_a_subsequence_in_any_case() {
        assert!(fuzzy("roundMoney", "mon"));
        assert!(!fuzzy("total", "tl2"));
    }
}
