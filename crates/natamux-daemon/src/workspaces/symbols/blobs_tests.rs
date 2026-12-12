#![allow(clippy::unwrap_used)]

use super::*;

fn def(name: &str, container: Option<&str>) -> Definition {
    Definition {
        name: name.into(),
        kind: Kind::Method,
        container: container.map(str::to_string),
        text: format!("function {name}"),
        row: 3,
        column: 4,
    }
}

fn facts() -> PhpFacts {
    PhpFacts {
        namespace: Some("App".into()),
        uses: vec![("F".into(), "App\\Foo".into())],
        classes: vec![PhpClass {
            name: "App\\B".into(),
            extends: Some("App\\A".into()),
            implements: vec!["App\\I".into()],
            traits: vec![],
        }],
        returns: vec![("App\\B::make".into(), "App\\B".into())],
        includes: vec!["lib/x.php".into()],
        props: vec![("App\\B::repo".into(), "App\\Repo".into())],
    }
}

fn temp_file(label: &str) -> (natamux_git::test_support::TempDir, PathBuf) {
    let dir = natamux_git::test_support::TempDir::new(label);
    let file = dir.path().join("symbols").join("repo.2.jsonl");
    (dir, file)
}

#[test]
fn blobs_are_kept_in_the_file_and_read_back_with_their_facts() {
    let (_dir, file) = temp_file("blobs-roundtrip");
    let mut store = BlobStore::open(Some(file.clone()));
    let one = store.make("o1", "PHP", vec![def("save", Some("B"))], Some(facts()));
    let two = store.make("o2", "PHP", vec![], None);
    store.add(&[one, two]).unwrap();

    let again = BlobStore::open(Some(file));
    assert_eq!(again.len(), 2);
    let entry = again.get("o1", "PHP").unwrap();
    assert_eq!(&*entry.defs[0].name, "save");
    assert_eq!(entry.defs[0].container.as_deref(), Some("B"));
    assert_eq!((entry.defs[0].row, entry.defs[0].column), (3, 4));
    assert_eq!(entry.facts.as_deref(), Some(&facts()));
    assert!(again.get("o1", "Python").is_none());
}

/// T-0443: the new kinds and the property types survive the file.
#[test]
fn the_new_kinds_and_property_types_are_kept_in_the_file() {
    let (_dir, file) = temp_file("blobs-kinds");
    let mut store = BlobStore::open(Some(file.clone()));
    let kinds = [Kind::Property, Kind::Const, Kind::File];
    let defs = kinds
        .iter()
        .map(|kind| Definition {
            kind: *kind,
            ..def("x", Some("B"))
        })
        .collect();
    let one = store.make("o1", "PHP", defs, Some(facts()));
    store.add(&[one]).unwrap();
    let entry = BlobStore::open(Some(file)).get("o1", "PHP").unwrap();
    let read: Vec<Kind> = entry.defs.iter().map(|def| def.kind).collect();
    assert_eq!(read, kinds);
    assert_eq!(entry.facts.as_deref().unwrap().props, facts().props);
}

#[test]
fn an_old_line_without_property_types_reads_with_none() {
    let (_dir, file) = temp_file("blobs-no-props");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(
        &file,
        "{\"o\":\"x\",\"l\":\"PHP\",\"d\":[],\"f\":{\"n\":null}}\n",
    )
    .unwrap();
    let entry = BlobStore::open(Some(file)).get("x", "PHP").unwrap();
    assert!(entry.facts.as_deref().unwrap().props.is_empty());
}

#[test]
fn a_line_that_cannot_be_read_is_left_out() {
    let (_dir, file) = temp_file("blobs-corrupt");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "not json\n{\"o\":\"x\",\"l\":\"Nope\",\"d\":[]}\n").unwrap();
    assert!(BlobStore::open(Some(file)).is_empty());
}

#[test]
fn names_are_shared_between_blobs() {
    let mut store = BlobStore::open(None);
    let one = store.make("o1", "PHP", vec![def("save", Some("B"))], None);
    let two = store.make("o2", "PHP", vec![def("save", Some("B"))], None);
    assert!(Arc::ptr_eq(&one.defs[0].name, &two.defs[0].name));
    assert!(Arc::ptr_eq(
        &one.defs[0].container.clone().unwrap(),
        &two.defs[0].container.clone().unwrap()
    ));
}

#[test]
fn the_file_is_rewritten_only_when_it_holds_over_twice_the_live_blobs() {
    let (_dir, file) = temp_file("blobs-compact");
    let mut store = BlobStore::open(Some(file.clone()));
    let all: Vec<_> = (0..10)
        .map(|n| store.make(&format!("o{n}"), "PHP", vec![def("f", None)], None))
        .collect();
    store.add(&all).unwrap();
    let live = |n: usize| -> HashSet<BlobKey> {
        all.iter()
            .take(n)
            .map(|e| (Arc::clone(&e.oid), e.lang))
            .collect()
    };
    assert!(!store.compact(&live(6), 0));
    assert!(store.compact(&live(2), 0));
    assert_eq!(store.len(), 2);
    assert_eq!(BlobStore::open(Some(file)).len(), 2);
}

fn blob(store: &mut BlobStore, n: usize) -> Arc<BlobEntry> {
    store.make(&format!("o{n}"), "PHP", vec![def("f", None)], None)
}

/// T-0438 B-E5: the live blobs are worth working out only once the file doubled after the last
/// compaction, also after a compaction that found nothing to drop.
#[test]
fn compaction_waits_until_the_file_doubled() {
    let mut store = BlobStore::open(None);
    let first: Vec<_> = (0..4).map(|n| blob(&mut store, n)).collect();
    store.add(&first).unwrap();
    assert!(store.wants_compact(0));
    let mut live: HashSet<BlobKey> = HashSet::new();
    for entry in &first {
        live.insert((Arc::clone(&entry.oid), entry.lang));
    }
    assert!(!store.compact(&live, 0));
    assert!(!store.wants_compact(0));
    let more: Vec<_> = (4..8).map(|n| blob(&mut store, n)).collect();
    store.add(&more).unwrap();
    assert!(!store.wants_compact(0));
    assert!(!store.wants_compact(100));
    let last = blob(&mut store, 8);
    store.add(&[last]).unwrap();
    assert!(store.wants_compact(0));
}

/// T-0438 B-E2: the typed read gives what the file holds, also an entry with no facts.
#[test]
fn a_store_made_later_reads_its_file_once() {
    let (_dir, file) = temp_file("blobs-later");
    let mut store = BlobStore::open(Some(file.clone()));
    let one = store.make("o1", "PHP", vec![def("save", None)], Some(facts()));
    store.add(&[one]).unwrap();
    let mut later = BlobStore::later(Some(file));
    assert!(later.is_empty());
    later.load();
    later.load();
    assert_eq!(later.len(), 1);
    let entry = later.get("o1", "PHP").unwrap();
    assert_eq!(entry.defs[0].container, None);
    assert_eq!(entry.facts.as_deref(), Some(&facts()));
}

#[cfg(unix)]
#[test]
fn the_index_files_and_folder_only_the_user_can_read() {
    use std::os::unix::fs::PermissionsExt;
    let mode =
        |path: &std::path::Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    let (_dir, file) = temp_file("blobs-modes");
    let mut store = BlobStore::open(Some(file.clone()));
    let all: Vec<_> = (0..4)
        .map(|n| store.make(&format!("o{n}"), "PHP", vec![def("f", None)], None))
        .collect();
    store.add(&all).unwrap();
    assert_eq!(mode(file.parent().unwrap()), 0o700);
    assert_eq!(mode(&file), 0o600);
    let live: HashSet<BlobKey> = all
        .iter()
        .take(1)
        .map(|e| (Arc::clone(&e.oid), e.lang))
        .collect();
    assert!(store.compact(&live, 0));
    assert_eq!(mode(&file), 0o600);
}
