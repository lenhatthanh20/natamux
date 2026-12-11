//! The parsers of the flag values.

use super::{MAX_BENCH_REPEAT, MAX_BENCH_TASKS, ONLY_FLOWS, ThemeMode};
use crate::app::theme_catalog::{ThemeKind, theme_of_slug};
use crate::bench::bench_view::{MAX_TERMINALS, Output};

pub(super) fn parse_count(text: &str, flag: &str, max: usize) -> Result<usize, String> {
    match text.parse::<usize>() {
        Ok(count) if (1..=max).contains(&count) => Ok(count),
        _ => Err(format!("{flag} is a number from 1 to {max}, not {text:?}")),
    }
}

pub(super) fn value(args: &mut impl Iterator<Item = String>, flag: &str) -> Result<String, String> {
    args.next().ok_or_else(|| format!("{flag} needs a value"))
}

pub(super) fn parse_theme(text: &str) -> Result<ThemeMode, String> {
    match text {
        "light" => Ok(ThemeMode::Light),
        "dark" => Ok(ThemeMode::Dark),
        _ => Err(format!("--theme is light or dark, not {text:?}")),
    }
}

pub(super) fn parse_theme_name(text: &str) -> Result<(&'static str, ThemeKind), String> {
    theme_of_slug(text).ok_or_else(|| format!("--theme-name does not know the theme {text:?}"))
}

pub(super) fn parse_terminals(text: &str) -> Result<u16, String> {
    match text.parse::<u16>() {
        Ok(count) if (1..=MAX_TERMINALS).contains(&count) => Ok(count),
        _ => Err(format!(
            "--terminals is a number from 1 to {MAX_TERMINALS}, not {text:?}"
        )),
    }
}

pub(super) fn parse_tasks(text: &str) -> Result<usize, String> {
    match text.parse::<usize>() {
        Ok(count) if (1..=MAX_BENCH_TASKS).contains(&count) => Ok(count),
        _ => Err(format!(
            "--bench-tasks is a number from 1 to {MAX_BENCH_TASKS}, not {text:?}"
        )),
    }
}

pub(super) fn parse_only(text: &str) -> Result<String, String> {
    if ONLY_FLOWS.contains(&text) {
        return Ok(text.to_string());
    }
    Err(format!(
        "--bench-only is one of {}, not {text:?}",
        ONLY_FLOWS.join(", ")
    ))
}

pub(super) fn parse_repeat(text: &str) -> Result<usize, String> {
    match text.parse::<usize>() {
        Ok(count) if (1..=MAX_BENCH_REPEAT).contains(&count) => Ok(count),
        _ => Err(format!(
            "--bench-repeat is a number from 1 to {MAX_BENCH_REPEAT}, not {text:?}"
        )),
    }
}

pub(super) fn parse_output(text: &str) -> Result<Output, String> {
    Output::parse(text).ok_or_else(|| format!("--output is flood or agent, not {text:?}"))
}

pub(super) fn parse_size(text: &str) -> Result<(u32, u32), String> {
    let bad = || format!("--size looks like 1280x800, not {text:?}");
    let (width, height) = text.split_once('x').ok_or_else(bad)?;
    let width: u32 = width.parse().map_err(|_| bad())?;
    let height: u32 = height.parse().map_err(|_| bad())?;
    if width < 200 || height < 200 {
        return Err(bad());
    }
    Ok((width, height))
}
