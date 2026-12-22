//! What the app opens or shows outside itself: links, HTML stage files and the file manager. One
//! place, so a file or an agent cannot start a program.

use std::net::IpAddr;
use std::path::{Path, PathBuf};

use gpui::App;

/// Only web and mail addresses open, so a file cannot start a program through another scheme.
pub fn is_safe_link(href: &str) -> bool {
    let Some((scheme, _)) = href.split_once(':') else {
        return false;
    };
    let mut chars = scheme.chars();
    let valid = chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c));
    valid && ["http", "https", "mailto"].contains(&scheme.to_ascii_lowercase().as_str())
}

/// Opens a safe link in the system handler. Any other link is ignored.
pub fn open_link(url: &str, cx: &App) {
    if is_safe_link(url) {
        cx.open_url(url);
    }
}

/// A stage HTML file opens in the default browser, so a Docs report shows as a page. Only a plain
/// `.html` or `.htm` file: a link or another type could start a program.
pub fn is_openable_html(path: &Path) -> bool {
    let html = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm"));
    html && std::fs::symlink_metadata(path).is_ok_and(|info| info.is_file())
}

/// Opens an HTML file in the system handler; false when `is_openable_html` refuses it.
pub fn open_local_html(path: &Path, cx: &App) -> bool {
    if !is_openable_html(path) {
        return false;
    }
    cx.open_with_system(path);
    true
}

/// What the menu item calls the system's file manager.
pub const REVEAL_LABEL: &str = if cfg!(target_os = "macos") {
    "Reveal in Finder"
} else if cfg!(windows) {
    "Reveal in File Explorer"
} else {
    "Open Containing Folder"
};

/// The path the file manager can select: the daemon is on this machine, so its paths are paths
/// here, and the path is still there. None turns the menu item off.
pub fn revealable(daemon_url: Option<&str>, path: Option<&str>) -> Option<PathBuf> {
    let path = PathBuf::from(path.filter(|_| daemon_url.is_some_and(on_this_machine))?);
    path.symlink_metadata().is_ok().then_some(path)
}

fn on_this_machine(daemon_url: &str) -> bool {
    let rest = daemon_url.strip_prefix("http://").unwrap_or(daemon_url);
    let authority = rest.split('/').next().unwrap_or_default();
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next(),
        None => authority.split(':').next(),
    }
    .unwrap_or_default();
    host == "localhost" || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// Selects the path in the file manager. It never opens the file, so it cannot start a program.
pub fn reveal_in_file_manager(path: &Path, cx: &App) {
    cx.reveal_path(path);
}

#[cfg(test)]
#[path = "links_tests.rs"]
mod tests;
