//! The languages of the own highlighter (the app's `text_view/highlight.rs`) and of the symbol
//! index (the daemon's `workspaces/symbols/`): how a path finds one, its
//! tree-sitter grammar and the query files that name its parts. A file takes its language by
//! extension.

/// A language: how a path finds it, its tree-sitter grammar and the query files that name its
/// parts.
pub struct Lang {
    /// The name the editor knows it by ("Shell Script").
    pub name: &'static str,
    /// Extensions and whole file names that pick it, compared without case.
    pub suffixes: &'static [&'static str],
    pub grammar: fn() -> tree_sitter::Language,
    /// The query files, in order. On the same text a later pattern wins over an earlier one.
    pub queries: &'static [QueryFile],
    /// Capture names of the vendored files, renamed to the names the theme knows. `None` drops
    /// the capture.
    pub renames: &'static [(&'static str, Option<&'static str>)],
}

/// One query file and its overlap rule.
pub struct QueryFile {
    pub text: &'static str,
    /// The tree-sitter CLI rule of the upstream files: when patterns of this file capture the
    /// same node, the first one wins. Own files use the editor rule (the last one wins).
    pub first_wins: bool,
}

macro_rules! query {
    ($lang:literal, $file:literal, $first_wins:literal) => {
        QueryFile {
            text: include_str!(concat!("../../assets/queries/", $lang, "/", $file, ".scm")),
            first_wins: $first_wins,
        }
    };
    ($lang:literal, $file:literal) => {
        query!($lang, $file, true)
    };
}

// The old editor coloured these upstream files by the editor rule (T-HL-1 shows it), so they
// take it too; so do the CSS and YAML ones below.
const JS: QueryFile = query!("javascript", "highlights", false);
const JSX: QueryFile = query!("javascript", "highlights-jsx", false);
const TS: QueryFile = query!("typescript", "highlights", false);
const JS_EXTRA: QueryFile = query!("javascript", "extra", false);
const TS_EXTRA: QueryFile = query!("typescript", "extra", false);
const JSX_EXTRA: QueryFile = query!("tsx", "extra", false);
const C: QueryFile = query!("c", "highlights");

#[cfg(feature = "all-grammars")]
pub const LANG_COUNT: usize = 32;
#[cfg(not(feature = "all-grammars"))]
pub const LANG_COUNT: usize = 11;

/// The languages in alphabetical order of their ids. A lookup takes the last one that fits: that
/// is why a `.c` file gets C++ (its suffix `C` fits without case).
pub static LANGS: [Lang; LANG_COUNT] = [
    #[cfg(feature = "all-grammars")]
    Lang {
        name: "Shell Script",
        suffixes: &[
            "sh",
            "bash",
            "bashrc",
            "bash_profile",
            "bash_aliases",
            "bash_login",
            "bash_logout",
            "brushrc",
            "bats",
            "envrc",
            "profile",
            "zsh",
            "zshrc",
            "zshenv",
            "zsh_profile",
            "zsh_aliases",
            "zsh_histfile",
            "zlogin",
            "zprofile",
            "PKGBUILD",
            "APKBUILD",
            "ebuild",
        ],
        grammar: || tree_sitter_bash::LANGUAGE.into(),
        queries: &[query!("bash", "highlights"), query!("bash", "extra", false)],
        renames: &[],
    },
    Lang {
        name: "C",
        suffixes: &["c"],
        grammar: || tree_sitter_c::LANGUAGE.into(),
        queries: &[C],
        renames: &[],
    },
    Lang {
        name: "C#",
        suffixes: &["cs", "csx"],
        grammar: || tree_sitter_c_sharp::LANGUAGE.into(),
        queries: &[query!("c-sharp", "highlights")],
        renames: &[],
    },
    Lang {
        name: "C++",
        suffixes: &[
            "cc", "ccm", "hh", "cpp", "cppm", "h", "hpp", "cxx", "cxxm", "hxx", "c++", "c++m",
            "h++", "hip", "ipp", "inl", "ino", "ixx", "cu", "cuh", "C", "H",
        ],
        grammar: || tree_sitter_cpp::LANGUAGE.into(),
        queries: &[
            C,
            query!("cpp", "highlights"),
            query!("cpp", "extra", false),
        ],
        renames: &[],
    },
    #[cfg(feature = "all-grammars")]
    Lang {
        name: "CSS",
        suffixes: &["css", "postcss", "pcss"],
        grammar: || tree_sitter_css::LANGUAGE.into(),
        queries: &[
            query!("css", "highlights", false),
            query!("css", "extra", false),
        ],
        renames: &[],
    },
    #[cfg(feature = "all-grammars")]
    Lang {
        name: "Diff",
        suffixes: &["diff", "patch"],
        grammar: || tree_sitter_diff::LANGUAGE.into(),
        queries: &[query!("diff", "highlights")],
        renames: &[("string.special.path", None)],
    },
    #[cfg(feature = "all-grammars")]
    Lang {
        name: "Env",
        suffixes: &[".env"],
        grammar: || tree_sitter_bash::LANGUAGE.into(),
        queries: &[query!("env", "highlights", false)],
        renames: &[],
    },
    #[cfg(feature = "all-grammars")]
    Lang {
        name: "Git Commit",
        suffixes: &[
            "TAG_EDITMSG",
            "MERGE_MSG",
            "COMMIT_EDITMSG",
            "NOTES_EDITMSG",
            "EDIT_DESCRIPTION",
        ],
        grammar: || tree_sitter_gitcommit::LANGUAGE.into(),
        queries: &[query!("gitcommit", "highlights")],
        // The upstream file uses its own names; these are the theme's.
        renames: &[
            ("branch", Some("string.special.symbol")),
            ("delta", None),
            ("delta.renamed", None),
            ("header", Some("tag")),
            ("minus", Some("diff.minus")),
            ("path", Some("string.special")),
            ("plus", Some("diff.plus")),
            ("trailer.key", Some("variable")),
            ("trailer.value", Some("string")),
        ],
    },
    Lang {
        name: "Go",
        suffixes: &["go"],
        grammar: || tree_sitter_go::LANGUAGE.into(),
        queries: &[query!("go", "highlights"), query!("go", "extra", false)],
        renames: &[],
    },
    #[cfg(feature = "all-grammars")]
    Lang {
        name: "Go Mod",
        suffixes: &["mod"],
        grammar: || tree_sitter_gomod::LANGUAGE.into(),
        queries: &[query!("gomod", "highlights")],
        renames: &[],
    },
    #[cfg(feature = "all-grammars")]
    Lang {
        name: "Go Work",
        suffixes: &["work"],
        grammar: || tree_sitter_gowork::LANGUAGE.into(),
        queries: &[query!("gowork", "highlights")],
        renames: &[],
    },
    #[cfg(feature = "all-grammars")]
    Lang {
        name: "Haskell",
        suffixes: &["hs"],
        grammar: || tree_sitter_haskell::LANGUAGE.into(),
        queries: &[query!("haskell", "highlights")],
        // A spell-check mark, not a colour.
        renames: &[("spell", None)],
    },
    #[cfg(feature = "all-grammars")]
    Lang {
        name: "HTML",
        suffixes: &["html", "htm", "xhtml"],
        grammar: || tree_sitter_html::LANGUAGE.into(),
        queries: &[query!("html", "highlights")],
        renames: &[],
    },
    Lang {
        name: "Java",
        suffixes: &["java"],
        grammar: || tree_sitter_java::LANGUAGE.into(),
        queries: &[query!("java", "highlights")],
        renames: &[],
    },
    Lang {
        name: "JavaScript",
        suffixes: &["js", "jsx", "mjs", "cjs"],
        grammar: || tree_sitter_typescript::LANGUAGE_TSX.into(),
        queries: &[JS, JSX, JS_EXTRA, JSX_EXTRA],
        renames: &[],
    },
    #[cfg(feature = "all-grammars")]
    Lang {
        name: "JSDoc",
        suffixes: &[],
        grammar: || tree_sitter_jsdoc::LANGUAGE.into(),
        queries: &[query!("jsdoc", "highlights")],
        renames: &[],
    },
    #[cfg(feature = "all-grammars")]
    Lang {
        name: "JSON",
        suffixes: &[
            "json",
            "flake.lock",
            "geojson",
            "topojson",
            "prettierrc",
            "json.dist",
            "deno.lock",
        ],
        grammar: || tree_sitter_json::LANGUAGE.into(),
        queries: &[query!("json", "highlights"), query!("json", "extra", false)],
        renames: &[
            ("escape", Some("string.escape")),
            ("string.special.key", Some("property")),
        ],
    },
    #[cfg(feature = "all-grammars")]
    Lang {
        name: "JSONC",
        suffixes: &[
            "jsonc",
            "bun.lock",
            "devcontainer.json",
            "pyrightconfig.json",
            "tsconfig.json",
            "luaurc",
            "swcrc",
            "babelrc",
            "eslintrc",
            "stylelintrc",
            "jshintrc",
        ],
        grammar: || tree_sitter_json::LANGUAGE.into(),
        queries: &[query!("json", "highlights"), query!("json", "extra", false)],
        renames: &[
            ("escape", Some("string.escape")),
            ("string.special.key", Some("property")),
        ],
    },
    #[cfg(feature = "all-grammars")]
    Lang {
        name: "Julia",
        suffixes: &["jl"],
        grammar: || tree_sitter_julia::LANGUAGE.into(),
        queries: &[query!("julia", "highlights")],
        renames: &[],
    },
    #[cfg(feature = "all-grammars")]
    Lang {
        name: "Markdown",
        suffixes: &["md", "mdx", "mdwn", "mdc", "markdown", "MD"],
        grammar: || tree_sitter_md::LANGUAGE.into(),
        queries: &[
            query!("markdown", "highlights"),
            query!("markdown", "extra", false),
        ],
        renames: &[
            ("text.literal", None),
            ("text.reference", Some("link_text")),
            ("text.title", Some("title")),
            ("text.uri", Some("link_uri")),
        ],
    },
    #[cfg(feature = "all-grammars")]
    Lang {
        name: "Markdown-Inline",
        suffixes: &[],
        grammar: || tree_sitter_md::INLINE_LANGUAGE.into(),
        queries: &[query!("markdown-inline", "highlights")],
        renames: &[],
    },
    #[cfg(feature = "all-grammars")]
    Lang {
        name: "OCaml",
        suffixes: &["ml"],
        grammar: || tree_sitter_ocaml::LANGUAGE_OCAML.into(),
        queries: &[query!("ocaml", "highlights")],
        renames: &[],
    },
    #[cfg(feature = "all-grammars")]
    Lang {
        name: "OCaml Interface",
        suffixes: &["mli"],
        grammar: || tree_sitter_ocaml::LANGUAGE_OCAML_INTERFACE.into(),
        queries: &[query!("ocaml", "highlights")],
        renames: &[],
    },
    Lang {
        name: "PHP",
        suffixes: &["php", "phtml", "php3", "php4", "php5", "phps"],
        grammar: || tree_sitter_php::LANGUAGE_PHP.into(),
        queries: &[query!("php", "highlights")],
        renames: &[],
    },
    Lang {
        name: "Python",
        suffixes: &["py", "pyi", "mpy"],
        grammar: || tree_sitter_python::LANGUAGE.into(),
        queries: &[
            query!("python", "highlights"),
            query!("python", "extra", false),
        ],
        renames: &[
            ("constant.builtin", None),
            ("constructor", Some("type")),
            ("function.method", Some("function")),
        ],
    },
    #[cfg(feature = "all-grammars")]
    Lang {
        name: "Regex",
        suffixes: &[],
        grammar: || tree_sitter_regex::LANGUAGE.into(),
        queries: &[query!("regex", "highlights")],
        renames: &[],
    },
    #[cfg(feature = "all-grammars")]
    Lang {
        name: "Ruby",
        suffixes: &["rb", "rake", "gemspec", "ru", "Gemfile", "Rakefile"],
        grammar: || tree_sitter_ruby::LANGUAGE.into(),
        queries: &[query!("ruby", "highlights")],
        renames: &[],
    },
    Lang {
        name: "Rust",
        suffixes: &["rs"],
        grammar: || tree_sitter_rust::LANGUAGE.into(),
        queries: &[query!("rust", "highlights"), query!("rust", "extra", false)],
        renames: &[
            ("attribute", None),
            ("constant.builtin", None),
            ("constructor", Some("type")),
            ("function.method", Some("function")),
            ("label", None),
            ("variable.builtin", Some("variable.special")),
        ],
    },
    #[cfg(feature = "all-grammars")]
    Lang {
        name: "Scala",
        suffixes: &["scala", "sc", "sbt"],
        grammar: || tree_sitter_scala::LANGUAGE.into(),
        queries: &[query!("scala", "highlights")],
        // A spell-check mark, not a colour.
        renames: &[("spell", None)],
    },
    Lang {
        name: "TSX",
        suffixes: &["tsx"],
        grammar: || tree_sitter_typescript::LANGUAGE_TSX.into(),
        queries: &[JS, JSX, TS, JS_EXTRA, JSX_EXTRA],
        renames: &[],
    },
    Lang {
        name: "TypeScript",
        suffixes: &["ts", "cts", "mts"],
        grammar: || tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        queries: &[JS, TS, JS_EXTRA, TS_EXTRA],
        renames: &[],
    },
    #[cfg(feature = "all-grammars")]
    Lang {
        name: "YAML",
        suffixes: &["yml", "yaml", "pixi.lock", "clang-format", "clangd", "bst"],
        grammar: || tree_sitter_yaml::LANGUAGE.into(),
        queries: &[query!("yaml", "highlights", false)],
        renames: &[("attribute", None), ("label", Some("type"))],
    },
];

/// The language of `path`: its extension (or its whole name when it has no dot) equals a
/// language name or suffix, without case. A `.env` file gives `env`.
pub fn lang_for(path: &str) -> Option<&'static Lang> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let key = name.rsplit_once('.').map_or(name, |(_, ext)| ext);
    LANGS.iter().rev().find(|lang| {
        lang.name.eq_ignore_ascii_case(key)
            || lang
                .suffixes
                .iter()
                .any(|suffix| suffix.eq_ignore_ascii_case(key) || has_dotted_suffix(name, suffix))
    })
}

/// A suffix with a dot (`tsconfig.json`) matches the end of the name after a dot, or the whole name.
fn has_dotted_suffix(name: &str, suffix: &str) -> bool {
    let (name, suffix) = (name.as_bytes(), suffix.as_bytes());
    name.len() >= suffix.len()
        && name[name.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
        && (name.len() == suffix.len() || name[name.len() - suffix.len() - 1] == b'.')
}
