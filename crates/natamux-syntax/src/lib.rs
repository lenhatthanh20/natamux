//! Languages, their tree-sitter grammars and queries, and what the editor and the symbol index
//! read from a syntax tree. No UI: the app and the daemon both use it (T-0434).

#[path = "outline/definitions.rs"]
pub mod definitions;
#[path = "languages/languages.rs"]
pub mod languages;
#[path = "outline/lookup.rs"]
pub mod lookup;
#[path = "outline/outline.rs"]
pub mod outline;
#[path = "outline/php_facts.rs"]
pub mod php_facts;
