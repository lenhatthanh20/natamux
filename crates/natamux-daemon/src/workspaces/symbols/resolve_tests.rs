#![allow(clippy::unwrap_used)]

use natamux_syntax::definitions::Definition;
use natamux_syntax::php_facts::PhpFacts;

use super::*;
use crate::workspaces::symbols::blobs::BlobStore;

struct File {
    path: &'static str,
    lang: &'static str,
    defs: Vec<Definition>,
    facts: Option<PhpFacts>,
}

fn def(name: &str, kind: Kind, container: Option<&str>, row: u32) -> Definition {
    Definition {
        name: name.into(),
        kind,
        container: container.map(str::to_string),
        text: format!("{} {name}", kind.as_str()),
        row,
        column: 0,
    }
}

fn file(path: &'static str, lang: &'static str, defs: Vec<Definition>) -> File {
    File {
        path,
        lang,
        defs,
        facts: None,
    }
}

fn class(name: &str, extends: Option<&str>, traits: &[&str], implements: &[&str]) -> PhpClass {
    PhpClass {
        name: name.into(),
        extends: extends.map(str::to_string),
        implements: implements.iter().map(|s| s.to_string()).collect(),
        traits: traits.iter().map(|s| s.to_string()).collect(),
    }
}

/// A PHP file with one class and one method.
fn php_class(path: &'static str, class: PhpClass, method: Option<&str>) -> File {
    let short = class.name.rsplit('\\').next().unwrap().to_string();
    let mut defs = vec![def(&short, Kind::Class, None, 0)];
    defs.extend(method.map(|m| def(m, Kind::Method, Some(&short), 2)));
    let facts = PhpFacts {
        classes: vec![class],
        ..PhpFacts::default()
    };
    File {
        path,
        lang: "PHP",
        defs,
        facts: Some(facts),
    }
}

fn snapshot(files: Vec<File>) -> Snapshot {
    let mut store = BlobStore::open(None);
    let mut out = Vec::new();
    for (n, file) in files.into_iter().enumerate() {
        let path = store.intern(file.path);
        out.push((
            path,
            store.make(&format!("o{n}"), file.lang, file.defs, file.facts),
        ));
    }
    Snapshot::new(out, false)
}

fn query(name: &str, want: &str, from: &str) -> DefinitionQuery {
    DefinitionQuery {
        name: name.into(),
        want: want.into(),
        from: from.into(),
        ..DefinitionQuery::default()
    }
}

fn paths(list: &SymbolList) -> Vec<&str> {
    list.hits.iter().map(|hit| hit.path.as_str()).collect()
}

#[test]
fn ranks_same_file_then_required_files_then_folder_then_family_then_rest() {
    let load = |row| vec![def("load", Kind::Method, Some("X"), row)];
    let mut from = file("web/main.php", "PHP", load(1));
    from.facts = Some(PhpFacts {
        includes: vec!["../lib/inc.php".into()],
        ..PhpFacts::default()
    });
    let snap = snapshot(vec![
        file("zz/other.py", "Python", load(1)),
        file("zz/other.php", "PHP", load(1)),
        file("web/near.php", "PHP", load(1)),
        file("lib/inc.php", "PHP", load(1)),
        from,
    ]);
    let found = definitions(
        &snap,
        &query("load", "method", "web/main.php"),
        &Types::default(),
    );
    assert_eq!(
        paths(&found),
        [
            "web/main.php",
            "lib/inc.php",
            "web/near.php",
            "zz/other.php",
            "zz/other.py"
        ]
    );
    assert!(found.hits.iter().all(|hit| !hit.exact));
}

#[test]
fn the_js_family_ranks_before_other_languages_and_c_with_cpp() {
    let load = || vec![def("load", Kind::Function, None, 1)];
    let snap = snapshot(vec![
        file("a/z.py", "Python", load()),
        file("b/y.ts", "TypeScript", load()),
        file("c/x.go", "Go", load()),
    ]);
    let found = definitions(
        &snap,
        &query("load", "function", "app/main.js"),
        &Types::default(),
    );
    assert_eq!(paths(&found)[0], "b/y.ts");
    let snap = snapshot(vec![
        file("a/z.rs", "Rust", load()),
        file("b/y.cpp", "C++", load()),
    ]);
    let found = definitions(
        &snap,
        &query("load", "function", "app/main.c"),
        &Types::default(),
    );
    assert_eq!(paths(&found)[0], "b/y.cpp");
}

#[test]
fn a_function_want_leaves_methods_out_and_php_functions_ignore_case() {
    let snap = snapshot(vec![
        file("a.php", "PHP", vec![def("Foo", Kind::Function, None, 1)]),
        file("b.php", "PHP", vec![def("foo", Kind::Method, Some("K"), 1)]),
    ]);
    let found = definitions(&snap, &query("foo", "function", "x.php"), &Types::default());
    assert_eq!(paths(&found), ["a.php"]);
    assert!(found.hits[0].exact);
    let found = definitions(&snap, &query("FOO", "method", "x.php"), &Types::default());
    assert!(found.hits.is_empty());
}

#[test]
fn a_class_goes_straight_to_the_method_of_its_parent() {
    let mut files = vec![
        php_class("A.php", class("App\\A", None, &[], &[]), Some("save")),
        php_class("B.php", class("App\\B", Some("App\\A"), &[], &[]), None),
    ];
    for n in 0..30 {
        let path: &'static str = Box::leak(format!("k{n}.php").into_boxed_str());
        files.push(php_class(
            path,
            class(&format!("App\\K{n}"), None, &[], &[]),
            Some("save"),
        ));
    }
    let snap = snapshot(files);
    let mut q = query("save", "method", "B.php");
    q.self_class = Some("App\\B".into());
    let found = definitions(&snap, &q, &Types::default());
    assert_eq!(paths(&found), ["A.php"]);
    assert!(found.hits[0].exact);
    // No class: all 31 `save` methods, none exact.
    let all = definitions(&snap, &query("save", "method", "B.php"), &Types::default());
    assert_eq!(all.hits.len(), 31);
    assert!(all.hits.iter().all(|hit| !hit.exact));
}

#[test]
fn the_chain_looks_in_traits_then_parents_then_interfaces() {
    let snap = snapshot(vec![
        php_class("T.php", class("T", None, &[], &[]), Some("make")),
        php_class("P.php", class("P", None, &[], &[]), Some("make")),
        php_class("I.php", class("I", None, &[], &[]), Some("only_i")),
        php_class("C.php", class("C", Some("P"), &["T"], &["I"]), None),
    ]);
    let ask = |name: &str| {
        let mut q = query(name, "method", "C.php");
        q.class = Some("C".into());
        definitions(&snap, &q, &Types::default())
    };
    assert_eq!(paths(&ask("make")), ["T.php"]);
    assert_eq!(paths(&ask("only_i")), ["I.php"]);
}

#[test]
fn a_loop_in_the_chain_ends_and_falls_back_to_the_ranked_list() {
    let snap = snapshot(vec![
        php_class("A.php", class("A", Some("B"), &[], &[]), None),
        php_class("B.php", class("B", Some("A"), &[], &[]), None),
        php_class("Z.php", class("Z", None, &[], &[]), Some("run")),
    ]);
    let mut q = query("run", "method", "A.php");
    q.self_class = Some("A".into());
    let found = definitions(&snap, &q, &Types::default());
    assert_eq!(paths(&found), ["Z.php"]);
    // One match is exact even without a class.
    assert!(found.hits[0].exact);
}

#[test]
fn a_long_chain_stops_at_twenty_steps() {
    let mut files = Vec::new();
    for n in 0..30 {
        let parent = format!("C{}", n + 1);
        let path: &'static str = Box::leak(format!("c{n}.php").into_boxed_str());
        files.push(php_class(
            path,
            class(&format!("C{n}"), Some(&parent), &[], &[]),
            None,
        ));
    }
    files.push(php_class(
        "end.php",
        class("C30", None, &[], &[]),
        Some("deep"),
    ));
    files.push(php_class(
        "other.php",
        class("Other", None, &[], &[]),
        Some("deep"),
    ));
    let snap = snapshot(files);
    let mut q = query("deep", "method", "c0.php");
    q.class = Some("C0".into());
    let found = definitions(&snap, &q, &Types::default());
    // Out of reach: the fallback lists both, none exact.
    assert_eq!(found.hits.len(), 2);
    assert!(found.hits.iter().all(|hit| !hit.exact));
}

#[test]
fn the_declared_return_type_of_a_call_gives_the_class() {
    let mut factory = php_class("F.php", class("Factory", None, &[], &[]), Some("make"));
    factory.facts.as_mut().unwrap().returns = vec![("Factory::make".into(), "Model".into())];
    let snap = snapshot(vec![
        factory,
        php_class("M.php", class("Model", None, &[], &[]), Some("save")),
        php_class("O.php", class("Other", None, &[], &[]), Some("save")),
    ]);
    let mut q = query("save", "method", "x.php");
    q.call_class = Some("Factory".into());
    q.call_name = Some("make".into());
    let found = definitions(&snap, &q, &Types::default());
    assert_eq!(paths(&found), ["M.php"]);
    assert!(found.hits[0].exact);
}

/// A PHP class `full` with the member `name` of `kind`.
fn php_member(path: &'static str, full: &str, name: &str, kind: Kind) -> File {
    let mut file = php_class(path, class(full, None, &[], &[]), None);
    let short = full.rsplit('\\').next().unwrap();
    file.defs.push(def(name, kind, Some(short), 3));
    file
}

#[test]
fn a_property_or_constant_is_found_through_the_class_chain() {
    let child = php_class("C.php", class("App\\C", Some("App\\P"), &[], &[]), None);
    let snap = snapshot(vec![
        php_member("P.php", "App\\P", "repo", Kind::Property),
        php_member("K.php", "App\\K", "repo", Kind::Property),
        php_member("Q.php", "App\\Q", "BAR", Kind::Const),
        child,
    ]);
    let mut q = query("repo", "property", "C.php");
    q.self_class = Some("App\\C".into());
    let found = definitions(&snap, &q, &Types::default());
    assert_eq!(paths(&found), ["P.php"]);
    assert!(found.hits[0].exact);
    let mut q = query("BAR", "const", "C.php");
    q.class = Some("App\\Q".into());
    let found = definitions(&snap, &q, &Types::default());
    assert_eq!(paths(&found), ["Q.php"]);
    assert_eq!(found.hits[0].kind, "const");
}

#[test]
fn a_class_with_a_full_name_is_the_one_exact_hit() {
    let snap = snapshot(vec![
        php_class("a/Foo.php", class("App\\Foo", None, &[], &[]), None),
        php_class("b/Foo.php", class("Other\\Foo", None, &[], &[]), None),
    ]);
    let mut q = query("Foo", "class", "z.php");
    q.class = Some("\\Other\\foo".into());
    let found = definitions(&snap, &q, &Types::default());
    assert_eq!(paths(&found), ["b/Foo.php"]);
    assert!(found.hits[0].exact);
    // A full name that no class has falls back to the short name.
    q.class = Some("Nope\\Foo".into());
    let found = definitions(&snap, &q, &Types::default());
    assert_eq!(found.hits.len(), 2);
    assert!(found.hits.iter().all(|hit| !hit.exact));
}

#[test]
fn the_declared_type_of_a_property_gives_the_receiver_class() {
    let mut service = php_class("S.php", class("App\\Svc", None, &[], &[]), None);
    service.facts.as_mut().unwrap().props = vec![("App\\Svc::repo".into(), "App\\Repo".into())];
    let snap = snapshot(vec![
        service,
        php_class("R.php", class("App\\Repo", None, &[], &[]), Some("find")),
        php_class("O.php", class("App\\Other", None, &[], &[]), Some("find")),
    ]);
    let mut q = query("find", "method", "S.php");
    q.prop_class = Some("App\\Svc".into());
    q.prop_name = Some("repo".into());
    let found = definitions(&snap, &q, &Types::default());
    assert_eq!(paths(&found), ["R.php"]);
    assert!(found.hits[0].exact);
}

#[test]
fn an_include_path_gives_the_files_that_end_with_it() {
    let snap = snapshot(vec![
        file("lib/util.php", "PHP", vec![]),
        file("old/lib/util.php", "PHP", vec![]),
        file("xlib/util.php", "PHP", vec![]),
        file("web/main.php", "PHP", vec![]),
    ]);
    let found = definitions(
        &snap,
        &query("./lib/util.php", "file", "web/main.php"),
        &Types::default(),
    );
    assert_eq!(paths(&found), ["lib/util.php", "old/lib/util.php"]);
    let kinds: Vec<&str> = found.hits.iter().map(|hit| hit.kind.as_str()).collect();
    assert_eq!(kinds, ["file", "file"]);
    assert!(!found.hits[0].exact);
    assert_eq!(found.hits[0].row, 0);
    assert_eq!(found.hits[0].text, "lib/util.php");
    let one = definitions(
        &snap,
        &query("xlib/util.php", "file", "web/main.php"),
        &Types::default(),
    );
    assert!(one.hits[0].exact);
}

#[test]
fn the_answer_has_at_most_fifty_hits() {
    let files = (0..60)
        .map(|n| {
            let path: &'static str = Box::leak(format!("d/f{n:02}.js").into_boxed_str());
            file(
                path,
                "JavaScript",
                vec![def("load", Kind::Function, None, n)],
            )
        })
        .collect();
    let found = definitions(
        &snapshot(files),
        &query("load", "any", "x.js"),
        &Types::default(),
    );
    assert_eq!(found.hits.len(), 50);
    assert!(found.truncated);
}

#[test]
fn search_finds_names_by_their_letters_best_first() {
    let snap = snapshot(vec![
        file("a.rs", "Rust", vec![def("load", Kind::Function, None, 1)]),
        file(
            "b.py",
            "Python",
            vec![def("download_all", Kind::Function, None, 1)],
        ),
        file("c.go", "Go", vec![def("lxoxd", Kind::Function, None, 1)]),
        file("d.go", "Go", vec![def("save", Kind::Function, None, 1)]),
    ]);
    let found = search(&snap, "LOD");
    let names: Vec<&str> = found.hits.iter().map(|h| h.path.as_str()).collect();
    assert_eq!(names, ["a.rs", "c.go", "b.py"]);
    assert!(search(&snap, "").hits.is_empty());
    assert!(search(&snap, "  ").hits.is_empty());
}

#[test]
fn search_stops_at_two_hundred() {
    let defs = (0..300)
        .map(|n| def(&format!("load{n}"), Kind::Function, None, n))
        .collect();
    let found = search(&snapshot(vec![file("a.rs", "Rust", defs)]), "load");
    assert_eq!(found.hits.len(), 200);
    assert!(found.truncated);
}

/// A snapshot with many shapes of names: PHP classes with chains, traits, interfaces and return
/// types; names in two letter cases; equal names in many files and folders.
fn mixed() -> Snapshot {
    let fun = |name: &str| vec![def(name, Kind::Function, None, 2)];
    let mut factory = php_class("a/F.php", class("N\\F", None, &[], &[]), Some("make"));
    factory.facts.as_mut().unwrap().returns = vec![
        ("N\\F::make".into(), "N\\M".into()),
        ("helper".into(), "N\\M".into()),
    ];
    let mut from = file("web/main.php", "PHP", fun("load"));
    from.facts = Some(PhpFacts {
        includes: vec!["../l/inc.php".into()],
        ..PhpFacts::default()
    });
    let mut files = vec![
        factory,
        from,
        php_class(
            "a/M.php",
            class("N\\M", Some("N\\B"), &["T"], &["I"]),
            Some("save"),
        ),
        php_class("a/B.php", class("N\\B", None, &[], &[]), Some("load")),
        php_class("a/T.php", class("T", None, &[], &[]), Some("touch")),
        php_class("a/I.php", class("I", None, &[], &[]), Some("only_i")),
        file("l/inc.php", "PHP", fun("Load")),
        file("l/x.py", "Python", fun("load")),
        file("l/x.ts", "TypeScript", fun("Load")),
    ];
    for n in 0..40 {
        let path: &'static str = Box::leak(format!("d{}/f{n:02}.js", n % 4).into_boxed_str());
        let defs = vec![
            def("load", Kind::Function, None, n),
            def(&format!("loader{}", n % 5), Kind::Method, None, n),
            def("save", Kind::Method, Some("K"), n),
        ];
        files.push(file(path, "JavaScript", defs));
    }
    snapshot(files)
}

/// T-0438 B-E4: the kept maps give the answers of the walk over every definition.
#[test]
fn definitions_and_search_equal_the_old_walk() {
    let snap = mixed();
    let types = Types::default();
    let mut asked = Vec::new();
    for name in "load LOAD Load save make touch only_i nope".split(' ') {
        for want in ["any", "function", "method", "class", "callable"] {
            for from in ["web/main.php", "d1/f01.js", "l/x.py", "x.rs"] {
                asked.push(query(name, want, from));
            }
        }
    }
    let mut chained = query("save", "method", "x.php");
    chained.call_class = Some("N\\F".into());
    chained.call_name = Some("make".into());
    let mut helper = query("touch", "method", "x.php");
    helper.call_name = Some("HELPER".into());
    let mut own = query("only_i", "any", "a/M.php");
    own.self_class = Some("\\N\\M".into());
    asked.extend([chained, helper, own]);
    for q in &asked {
        assert_eq!(
            definitions(&snap, q, &types),
            old::definitions(&snap, q, &types),
            "{q:?}"
        );
    }
    for term in ["lod", "LOAD", "loader3", "s", "ae", "zz", "", "only"] {
        assert_eq!(search(&snap, term), old::search(&snap, term), "{term}");
    }
}
