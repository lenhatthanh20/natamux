//! The search and replace in files routes (T-0432): `POST /tasks/:id/search` and
//! `POST /tasks/:id/replace`.

use serde::{Deserialize, Serialize};

/// What to search for, and where. The body of `POST /tasks/:id/search`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchQuery {
    pub term: String,
    #[serde(default)]
    pub match_case: bool,
    #[serde(default)]
    pub whole_word: bool,
    #[serde(default)]
    pub regex: bool,
    /// The file mask, as in `*.rs, !*_tests.rs`. Empty: every file.
    #[serde(default)]
    pub mask: String,
    /// A folder of the worktree, with `/` between its parts. Empty: the whole worktree.
    #[serde(default)]
    pub folder: String,
}

/// One line of a file with at least one match.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LineMatch {
    /// The line of the first match, from 1.
    pub line: u32,
    /// The column of the first match in chars, from 1.
    pub column: u32,
    /// The byte range of the first match in the file.
    pub start: u64,
    pub end: u64,
    /// The byte where the line starts in the file.
    pub line_start: u64,
    /// The line without its line end, cut around the first match when it is long.
    pub line_text: String,
    /// The matches inside `line_text`, as char ranges `[from, to)`.
    pub ranges: Vec<(u32, u32)>,
    /// The byte start in the file of every match that starts on this line.
    pub starts: Vec<u64>,
}

/// The matching lines of one file. `version` is the sha256 of the bytes that were searched; a
/// replace sends it back.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileMatches {
    pub path: String,
    pub version: String,
    pub matches: Vec<LineMatch>,
    /// Every match of the file, also those of lines the answer leaves out.
    pub match_count: u32,
}

/// Why an answer does not hold every match.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Truncated {
    /// More matching lines than the daemon returns.
    Matches,
    /// The worktree has more files than the daemon lists.
    Files,
    /// The search ran out of time.
    Time,
}

/// The answer of `POST /tasks/:id/search`: files in path order, lines in line order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchAnswer {
    #[serde(default)]
    pub files: Vec<FileMatches>,
    #[serde(default)]
    pub match_count: u32,
    #[serde(default)]
    pub file_count: u32,
    #[serde(default)]
    pub truncated: Option<Truncated>,
}

/// One file of a replace. `starts`: the byte starts of the matches to replace; None replaces
/// every match of the file.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ReplaceFile {
    pub path: String,
    pub version: String,
    #[serde(default)]
    pub starts: Option<Vec<u64>>,
}

/// The body of `POST /tasks/:id/replace`: the search again, what goes in, and the files.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplaceRequest {
    #[serde(flatten)]
    pub query: SearchQuery,
    #[serde(default)]
    pub with: String,
    #[serde(default)]
    pub preserve_case: bool,
    pub files: Vec<ReplaceFile>,
}

/// Why a file of a replace was left as it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Skipped {
    /// The file is not the one that was searched any more.
    Changed,
    /// The new text would be over the size limit of a file.
    TooLarge,
    /// Not a text file inside the worktree, or it could not be read.
    Unreadable,
    WriteFailed,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ReplacedFile {
    pub path: String,
    /// How many matches were replaced.
    pub replaced: u32,
    /// The version after the write. None when the file was skipped.
    pub version: Option<String>,
    pub skipped: Option<Skipped>,
}

/// The answer of `POST /tasks/:id/replace`: one entry per file asked for, in that order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct ReplaceAnswer {
    #[serde(default)]
    pub files: Vec<ReplacedFile>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_search_answer_like_the_daemon_sends_it() {
        let answer: SearchAnswer = serde_json::from_str(
            r#"{"files":[{"path":"a.rs","version":"v1","matchCount":2,"matches":[
                {"line":3,"column":5,"start":40,"end":43,"lineStart":36,"lineText":"let foo = foo;",
                 "ranges":[[4,7],[10,13]],"starts":[40,46]}]}],
                "matchCount":2,"fileCount":1,"truncated":"matches"}"#,
        )
        .unwrap();
        assert_eq!(answer.truncated, Some(Truncated::Matches));
        let line = &answer.files[0].matches[0];
        assert_eq!((line.line, line.column, line.line_start), (3, 5, 36));
        assert_eq!(line.ranges, [(4, 7), (10, 13)]);
        assert_eq!(line.starts, [40, 46]);
    }

    #[test]
    fn writes_a_replace_request_with_the_search_fields_beside_the_files() {
        let request = ReplaceRequest {
            query: SearchQuery {
                term: "foo".to_owned(),
                match_case: true,
                ..SearchQuery::default()
            },
            with: "bar".to_owned(),
            preserve_case: false,
            files: vec![ReplaceFile {
                path: "a.rs".to_owned(),
                version: "v1".to_owned(),
                starts: Some(vec![40]),
            }],
        };
        let json = serde_json::to_value(&request).unwrap();
        assert_eq!(json["term"], "foo");
        assert_eq!(json["matchCase"], true);
        assert_eq!(json["preserveCase"], false);
        assert_eq!(json["files"][0]["starts"][0], 40);
        let back: ReplaceRequest = serde_json::from_value(json).unwrap();
        assert_eq!(back, request);
    }

    #[test]
    fn reads_a_replace_answer_with_a_skipped_file() {
        let answer: ReplaceAnswer = serde_json::from_str(
            r#"{"files":[{"path":"a.rs","replaced":2,"version":"v2","skipped":null},
                {"path":"b.rs","replaced":0,"version":null,"skipped":"too_large"}]}"#,
        )
        .unwrap();
        assert_eq!(answer.files[0].replaced, 2);
        assert_eq!(answer.files[1].skipped, Some(Skipped::TooLarge));
    }
}
