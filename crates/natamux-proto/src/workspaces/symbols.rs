//! The code index of a workspace: the answers of `GET /tasks/:id/symbols`, `.../definitions` and
//! `.../state` (T-0434).

use serde::{Deserialize, Serialize};

/// One place where a name is defined. `row` and `column` start at 0.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SymbolHit {
    pub path: String,
    pub row: u32,
    pub column: u32,
    pub text: String,
    pub kind: String,
    #[serde(default)]
    pub container: Option<String>,
    /// Found through a known class or as the only match: the editor may jump without a picker.
    #[serde(default)]
    pub exact: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SymbolList {
    #[serde(default)]
    pub hits: Vec<SymbolHit>,
    #[serde(default)]
    pub truncated: bool,
}

/// `state`: "none", "building" or "ready".
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexState {
    pub state: String,
    #[serde(default)]
    pub done: u64,
    #[serde(default)]
    pub total: u64,
    #[serde(default)]
    pub files: u64,
    #[serde(default)]
    pub truncated: bool,
}

/// What the editor knows about the name at the cursor. `types`: `ext:Language` pairs joined by
/// `,` (`phpx:PHP,inc:PHP`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DefinitionQuery {
    pub name: String,
    pub want: String,
    #[serde(default)]
    pub class: Option<String>,
    #[serde(default)]
    pub self_class: Option<String>,
    #[serde(default)]
    pub call_class: Option<String>,
    #[serde(default)]
    pub call_name: Option<String>,
    pub from: String,
    #[serde(default)]
    pub types: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_hit_list_and_a_state_with_missing_fields() {
        let list: SymbolList = serde_json::from_str(
            r#"{"hits":[{"path":"a.rs","row":1,"column":2,"text":"fn load","kind":"function"}]}"#,
        )
        .unwrap();
        assert_eq!(list.hits[0].container, None);
        assert!(!list.hits[0].exact && !list.truncated);
        let state: IndexState = serde_json::from_str(r#"{"state":"building","done":4}"#).unwrap();
        assert_eq!((state.done, state.total), (4, 0));
    }

    #[test]
    fn a_query_uses_camel_case_names() {
        let query = DefinitionQuery {
            name: "save".into(),
            want: "method".into(),
            self_class: Some("App\\A".into()),
            from: "a.php".into(),
            ..Default::default()
        };
        let text = serde_json::to_string(&query).unwrap();
        assert!(text.contains("\"selfClass\":\"App\\\\A\""));
    }
}
