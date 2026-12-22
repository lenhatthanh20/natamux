use super::*;

#[test]
fn opens_a_web_link_outside_the_app() {
    for href in [
        "https://example.com",
        "http://example.com",
        "mailto:a@b.c",
        "HTTPS://example.com",
        "MailTo:a@b.c",
    ] {
        assert!(is_safe_link(href), "{href}");
    }
}

#[test]
fn refuses_any_other_link_target() {
    for href in [
        "javascript:alert(1)",
        "JavaScript:alert(1)",
        " javascript:alert(1)",
        "java\tscript:alert(1)",
        "data:text/html,hi",
        "vbscript:msgbox",
        "file:///etc/passwd",
        "ssh://host",
        "zed://settings",
        "myapp://run",
        "plan.md",
        "#sec",
        "",
        "//example.com",
        "1http://x",
    ] {
        assert!(!is_safe_link(href), "{href}");
    }
}

fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

/// A direct `open_url` would skip the scheme check.
#[test]
fn only_links_rs_calls_open_url() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    let call = ["open", "_url("].concat();
    let found: Vec<_> = files
        .iter()
        .filter(|path| !path.ends_with("app/links.rs") && !path.ends_with("app/links_tests.rs"))
        .filter(|path| std::fs::read_to_string(path).unwrap().contains(&call))
        .collect();
    assert!(found.is_empty(), "use open_link instead: {found:?}");
}

#[test]
fn opens_only_a_plain_html_file() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let folder = std::env::temp_dir().join(format!("natamux-links-{unique}"));
    std::fs::create_dir_all(&folder).unwrap();
    for name in ["report.html", "page.HTM"] {
        std::fs::write(folder.join(name), "<p>r</p>").unwrap();
        assert!(is_openable_html(&folder.join(name)), "{name}");
    }
    std::fs::write(folder.join("run.command"), "x").unwrap();
    std::fs::write(folder.join("notes.txt"), "x").unwrap();
    std::fs::create_dir(folder.join("dir.html")).unwrap();
    for name in ["run.command", "notes.txt", "dir.html", "gone.html"] {
        assert!(!is_openable_html(&folder.join(name)), "{name}");
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(folder.join("run.command"), folder.join("link.html")).unwrap();
        assert!(!is_openable_html(&folder.join("link.html")));
    }
    std::fs::remove_dir_all(&folder).ok();
}

#[test]
fn reveals_only_a_path_that_is_on_this_machine() {
    let here = env!("CARGO_MANIFEST_DIR");
    let local = "http://127.0.0.1:4317";
    for url in [local, "http://localhost:4317/api", "http://[::1]:4317"] {
        let shown = revealable(Some(url), Some(here));
        assert_eq!(shown, Some(PathBuf::from(here)), "{url}");
    }
    for url in [
        "http://10.0.0.2:4317",
        "http://mac.local:4317",
        "http://127.0.0.1.example.com",
    ] {
        assert_eq!(revealable(Some(url), Some(here)), None, "{url}");
    }
    assert_eq!(revealable(None, Some(here)), None);
    assert_eq!(revealable(Some(local), None), None);
    let gone = format!("{here}/no-such-file");
    assert_eq!(revealable(Some(local), Some(&gone)), None);
}
