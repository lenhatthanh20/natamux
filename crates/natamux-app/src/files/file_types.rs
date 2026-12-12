//! Custom file extensions (T-0428): in Settings > Editor > Languages the user picks a language
//! and gives it more extensions, as PhpStorm's File Types (`phpx` for PHP). Icons and colours then
//! treat `Error.phpx` as a PHP file.

use std::borrow::Cow;

use gpui::{App, Context, Global, Subscription};

use crate::git::languages::{LANGS, Lang, lang_for};

/// Extension (lower case, no dot) to the name of a language of `LANGS`, in the order added.
pub type Associations = Vec<(String, String)>;

/// Parts of other languages, never a file of their own: not offered in the picker.
const INNER_LANGS: [&str; 3] = ["JSDoc", "Markdown-Inline", "Regex"];

struct FileTypes(Associations);

impl Global for FileTypes {}

/// Keeps `map` for the lookups below (`app/appearance.rs::apply` calls it with `view.json`'s).
pub fn set(map: &[(String, String)], cx: &mut App) {
    if cx.try_global::<FileTypes>().is_some_and(|now| now.0 == map) {
        return;
    }
    cx.set_global(FileTypes(map.to_vec()));
}

/// Calls `on_change` when the user's file types change (`set` with another map).
pub fn observe<T: 'static>(
    cx: &mut Context<T>,
    on_change: impl FnMut(&mut T, &mut Context<T>) + 'static,
) -> Subscription {
    cx.observe_global::<FileTypes>(on_change)
}

fn map(cx: &App) -> &[(String, String)] {
    cx.try_global::<FileTypes>()
        .map_or(&[], |types| types.0.as_slice())
}

/// The language of `path`, after the user's extensions.
pub fn lang_of(path: &str, cx: &App) -> Option<&'static Lang> {
    mapped_lang(path, map(cx))
}

/// The extensions as the daemon's `types` param (T-0434), `phpx:PHP,inc:PHP`: its index reads
/// `Error.phpx` as PHP too.
pub fn types_param(cx: &App) -> String {
    types_text(map(cx))
}

pub fn types_text(map: &[(String, String)]) -> String {
    let pairs: Vec<String> = map
        .iter()
        .map(|(ext, lang)| format!("{ext}:{lang}"))
        .collect();
    pairs.join(",")
}

/// `path` as the icon lookup should see it, after the user's extensions.
pub fn typed_path<'a>(path: &'a str, cx: &App) -> Cow<'a, str> {
    mapped_path(path, map(cx))
}

/// The language of `path`: the one its extension was given to, else the built-in lookup.
pub fn mapped_lang(path: &str, map: &[(String, String)]) -> Option<&'static Lang> {
    match mapped_name(path, map) {
        Some((_, name)) => lang_named(name),
        None => lang_for(path),
    }
}

/// `path` with a mapped extension swapped for the first built-in suffix of its language
/// (`Error.phpx` -> `Error.php`), so the icon tables find it.
pub fn mapped_path<'a>(path: &'a str, map: &[(String, String)]) -> Cow<'a, str> {
    let Some((stem, name)) = mapped_name(path, map) else {
        return Cow::Borrowed(path);
    };
    match lang_named(name).and_then(|lang| lang.suffixes.first()) {
        Some(suffix) => Cow::Owned(format!("{stem}{}", suffix.trim_start_matches('.'))),
        None => Cow::Borrowed(path),
    }
}

/// The path up to and with the extension's dot, and the language name its extension maps to. A
/// name that starts with its only dot (`.phpx`) has no extension, as in `file_icons.rs`.
fn mapped_name<'a, 'm>(path: &'a str, map: &'m [(String, String)]) -> Option<(&'a str, &'m str)> {
    let name_start = path.rfind('/').map_or(0, |at| at + 1);
    let dot = path[name_start..].rfind('.').filter(|dot| *dot > 0)?;
    let extension = &path[name_start + dot + 1..];
    map.iter()
        .find(|(from, _)| from.eq_ignore_ascii_case(extension))
        .map(|(_, name)| (&path[..name_start + dot + 1], name.as_str()))
}

/// The language with this name, without case.
pub fn lang_named(name: &str) -> Option<&'static Lang> {
    LANGS
        .iter()
        .find(|lang| lang.name.eq_ignore_ascii_case(name))
}

/// The languages the picker offers, by name.
pub fn pickable_langs() -> Vec<&'static Lang> {
    let mut langs: Vec<&'static Lang> = LANGS
        .iter()
        .filter(|lang| !INNER_LANGS.contains(&lang.name))
        .collect();
    langs.sort_by_key(|lang| lang.name.to_lowercase());
    langs
}

/// The extensions the user gave `lang`, in the order added.
pub fn extensions_of(map: &[(String, String)], lang: &str) -> Vec<String> {
    map.iter()
        .filter(|(_, name)| name == lang)
        .map(|(from, _)| from.clone())
        .collect()
}

/// `map` with `lang`'s extensions set to `extensions`. An extension another language had moves
/// to `lang`.
pub fn with_extensions(
    map: &[(String, String)],
    lang: &str,
    extensions: &[String],
) -> Associations {
    let mut next: Associations = map
        .iter()
        .filter(|(from, name)| name != lang && !extensions.contains(from))
        .cloned()
        .collect();
    next.extend(
        extensions
            .iter()
            .map(|from| (from.clone(), lang.to_owned())),
    );
    next
}

/// The text of the Extensions field: `phpx, inc`.
pub fn format_extensions(extensions: &[String]) -> String {
    extensions.join(", ")
}

/// The extensions an Extensions text holds, split by commas or spaces, or why it is wrong.
pub fn parse_extensions(text: &str) -> Result<Vec<String>, String> {
    let mut extensions: Vec<String> = Vec::new();
    for entry in text.split(|c: char| c == ',' || c.is_whitespace()) {
        let extension = clean(entry);
        if extension.is_empty() {
            continue;
        }
        if extension.contains(['/', '\\', '=', '*']) {
            return Err(format!(
                "\u{201c}{entry}\u{201d}: give the extension only, as phpx"
            ));
        }
        // Only the text after the last dot of a file name is looked up, so "blade.php" would be
        // kept, shown, and never match.
        if extension.contains('.') {
            return Err(format!(
                "\u{201c}{entry}\u{201d}: give the last extension only, as php"
            ));
        }
        if !extensions.contains(&extension) {
            extensions.push(extension);
        }
    }
    Ok(extensions)
}

/// An extension as kept: trimmed, lower case, without a leading dot.
pub fn clean(extension: &str) -> String {
    extension.trim().trim_start_matches('.').to_lowercase()
}

/// The group footnote: every extension the user added, with its language.
pub fn summary(map: &[(String, String)]) -> String {
    if map.is_empty() {
        return "No extra extensions yet. Pick a language, then type its extensions.".to_owned();
    }
    let pairs: Vec<String> = map
        .iter()
        .map(|(from, name)| format!(".{from} \u{2192} {name}"))
        .collect();
    format!("Extra: {}", pairs.join(", "))
}

#[cfg(test)]
#[path = "file_types_tests.rs"]
mod tests;
