//! Links the app opens outside itself. One check, so a file or an agent cannot start a program
//! through another scheme.

use std::path::Path;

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

#[cfg(test)]
#[path = "links_tests.rs"]
mod tests;
