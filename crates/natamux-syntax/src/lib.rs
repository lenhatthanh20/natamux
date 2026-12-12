//! Languages, their tree-sitter grammars and queries, and what the editor and the symbol index
//! read from a syntax tree. No UI: the app and the daemon both use it (T-0434).

#[path = "outline/definitions.rs"]
pub mod definitions;
#[path = "languages/languages.rs"]
pub mod languages;
#[path = "outline/lookup.rs"]
pub mod lookup;
#[path = "outline/lookup_base.rs"]
mod lookup_base;
#[path = "outline/lookup_php.rs"]
mod lookup_php;
#[path = "outline/outline.rs"]
pub mod outline;
#[path = "outline/php_facts.rs"]
pub mod php_facts;
#[path = "outline/php_index.rs"]
mod php_index;
#[path = "outline/php_types.rs"]
mod php_types;
#[path = "outline/php_vars.rs"]
pub mod php_vars;
#[path = "outline/usages.rs"]
pub mod usages;
