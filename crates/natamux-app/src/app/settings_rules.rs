//! The rules of the Settings popup (T-0174, T-0306): its box, its pages, the page it opens on
//! and shows, the search over the app's rows and the projects, and the steps of the font size.

use natamux_proto::projects::repo::Repo;

use crate::components::colors::TileColor;
use crate::palette::fuzzy::fuzzy_match;
use crate::terminals::terminal_font::{BUILT_IN_SIZE, MAX_SIZE, MIN_SIZE, size_ok};

/// The Agents page header's summary line.
pub const AGENTS_SUMMARY: &str =
    "Built-in agents and your own agent commands · custom agents need Save";

/// The Security page header's summary line.
pub const SECURITY_SUMMARY: &str =
    "Strict mode for high-security work \u{b7} changes apply at once";

/// The Phone page header's summary line.
pub const PHONE_SUMMARY: &str =
    "Use Natamux from your phone over a private network \u{b7} changes apply at once";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsPage {
    General,
    Appearance,
    /// Saving and languages: Clean on save and the user's file types (T-0428).
    Editor,
    /// The built-in agents and the custom ones (`custom-agents.json`).
    Agents,
    /// Strict mode and its keys (`security.json`, `GET /security`).
    Security,
    /// The phone page of the daemon (`GET /mobile`), T-0474.
    Phone,
    /// The settings of the project with this id (`.natamux.json`).
    Project(String),
}

/// Where focus goes when Settings opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsFocus {
    Search,
    /// The Font family field (the account menu's "Terminal font…").
    Font,
    /// The page itself (a project's Settings button).
    Page,
}

/// The page Settings opens on: the one asked for, else the one on screen, else the last one.
pub fn page_to_open(
    asked: Option<SettingsPage>,
    shown: Option<&SettingsPage>,
    last: &SettingsPage,
) -> SettingsPage {
    asked
        .or_else(|| shown.cloned())
        .unwrap_or_else(|| last.clone())
}

/// The Settings popup's box in the window, in px (T-0306, mockup A). Fixed px, not rems, so it
/// fits the window at every UI size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PopupBounds {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

/// At most 1040 x 720, at least 32 px from the window's sides and 48 px from its top and bottom,
/// centered both ways.
pub fn popup_bounds(window_width: f32, window_height: f32) -> PopupBounds {
    let width = 1040_f32.min(window_width - 64.).max(0.);
    let height = 720_f32.min(window_height - 96.).max(0.);
    PopupBounds {
        left: (window_width - width) / 2.,
        top: (window_height - height) / 2.,
        width,
        height,
    }
}

/// The size in px of a sheet that fills the Settings popup (T-0313, the stage sheet): 24 px from
/// each side of the popup, at most 960 x 640. It is centered in the window, as the popup is.
pub fn sheet_fill_size(window_width: f32, window_height: f32) -> (f32, f32) {
    let popup = popup_bounds(window_width, window_height);
    (
        960_f32.min(popup.width - 48.).max(0.),
        640_f32.min(popup.height - 48.).max(0.),
    )
}

/// The page drawn: a project that is gone shows Appearance.
pub fn shown_page(page: &SettingsPage, repos: &[Repo]) -> SettingsPage {
    match page {
        SettingsPage::Project(id) if !repos.iter().any(|repo| &repo.id == id) => {
            SettingsPage::Appearance
        }
        page => page.clone(),
    }
}

/// The title of a page: its name, or the project's.
pub fn page_title(page: &SettingsPage, repos: &[Repo]) -> String {
    match page {
        SettingsPage::General => "General".to_owned(),
        SettingsPage::Appearance => "Appearance".to_owned(),
        SettingsPage::Editor => "Editor".to_owned(),
        SettingsPage::Agents => "Agents".to_owned(),
        SettingsPage::Security => "Security".to_owned(),
        SettingsPage::Phone => "Phone".to_owned(),
        SettingsPage::Project(id) => repos
            .iter()
            .find(|repo| &repo.id == id)
            .map_or_else(|| id.clone(), |repo| repo.name.clone()),
    }
}

/// The tile of an app page in the nav and its header: (Lucide icon name, colour). A project
/// shows its letter avatar instead.
pub fn page_tile(page: &SettingsPage) -> Option<(&'static str, TileColor)> {
    match page {
        SettingsPage::General => Some(("sliders-vertical", TileColor::Gray)),
        SettingsPage::Appearance => Some(("palette", TileColor::Blue)),
        SettingsPage::Editor => Some(("braces", TileColor::Violet)),
        SettingsPage::Agents => Some(("bot", TileColor::Green)),
        SettingsPage::Security => Some(("shield", TileColor::Red)),
        SettingsPage::Phone => Some(("smartphone", TileColor::Cyan)),
        SettingsPage::Project(_) => None,
    }
}

/// The line under an app page's title. A project page writes its own.
pub fn page_summary(page: &SettingsPage) -> &'static str {
    match page {
        SettingsPage::General => "Notifications and updates \u{b7} changes apply at once",
        SettingsPage::Appearance => {
            "Theme, UI size, sidebar and terminal font \u{b7} changes apply at once"
        }
        SettingsPage::Editor => {
            "Font, explorer, code index, saving and languages \u{b7} changes apply at once"
        }
        SettingsPage::Agents => AGENTS_SUMMARY,
        SettingsPage::Security => SECURITY_SUMMARY,
        SettingsPage::Phone => PHONE_SUMMARY,
        SettingsPage::Project(_) => "",
    }
}

/// The rows of the app's pages, in the order they are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingRow {
    Notify,
    NotifyAlways,
    /// A note for a turn that background work started (T-0390).
    NotifyBackground,
    /// The user's own command for a ring (`app/notify_command.rs`).
    NotifyCommand,
    /// Background work with no sign of life for a while needs you (T-0390).
    FlagBackground,
    /// The macOS menu bar item (T-0484); other systems hide the row.
    MenuBar,
    /// No idle sleep while agents work (`app/keep_awake.rs`), on macOS only.
    KeepAwake,
    /// The version, the updater's state and Check now (or Restart to Update).
    UpdatesVersion,
    UpdatesAuto,
    /// The font size of the code views and the diff (T-0445).
    EditorFontSize,
    EditorLineHeight,
    /// The Files tab's root folder row (T-0433).
    ShowRootFolder,
    /// The daemon's code index, off until switched on (T-0468).
    CodeIndex,
    CleanOnSave,
    /// The language whose extra extensions the next row edits (T-0428).
    Language,
    /// The picked language's extra extensions, as `phpx` for PHP.
    Extensions,
    Theme,
    LightTheme,
    DarkTheme,
    UiSize,
    SidebarIds,
    FontFamily,
    FontSize,
    CustomAgents,
}

impl SettingRow {
    pub const ALL: [SettingRow; 24] = [
        SettingRow::Notify,
        SettingRow::NotifyAlways,
        SettingRow::NotifyBackground,
        SettingRow::NotifyCommand,
        SettingRow::FlagBackground,
        SettingRow::MenuBar,
        SettingRow::KeepAwake,
        SettingRow::UpdatesVersion,
        SettingRow::UpdatesAuto,
        SettingRow::EditorFontSize,
        SettingRow::EditorLineHeight,
        SettingRow::ShowRootFolder,
        SettingRow::CodeIndex,
        SettingRow::CleanOnSave,
        SettingRow::Language,
        SettingRow::Extensions,
        SettingRow::Theme,
        SettingRow::LightTheme,
        SettingRow::DarkTheme,
        SettingRow::UiSize,
        SettingRow::SidebarIds,
        SettingRow::FontFamily,
        SettingRow::FontSize,
        SettingRow::CustomAgents,
    ];

    /// False for a row this system has no use for.
    pub fn available(self) -> bool {
        !matches!(self, SettingRow::MenuBar | SettingRow::KeepAwake) || cfg!(target_os = "macos")
    }

    pub fn page(self) -> SettingsPage {
        match self {
            SettingRow::Notify
            | SettingRow::NotifyAlways
            | SettingRow::NotifyBackground
            | SettingRow::NotifyCommand
            | SettingRow::FlagBackground
            | SettingRow::MenuBar
            | SettingRow::KeepAwake
            | SettingRow::UpdatesVersion
            | SettingRow::UpdatesAuto => SettingsPage::General,
            SettingRow::EditorFontSize
            | SettingRow::EditorLineHeight
            | SettingRow::ShowRootFolder
            | SettingRow::CodeIndex
            | SettingRow::CleanOnSave
            | SettingRow::Language
            | SettingRow::Extensions => SettingsPage::Editor,
            SettingRow::CustomAgents => SettingsPage::Agents,
            _ => SettingsPage::Appearance,
        }
    }

    /// The group title the row sits under on its page.
    pub fn group(self) -> &'static str {
        match self {
            SettingRow::Notify
            | SettingRow::NotifyAlways
            | SettingRow::NotifyBackground
            | SettingRow::NotifyCommand
            | SettingRow::FlagBackground
            | SettingRow::MenuBar => "Notifications",
            SettingRow::KeepAwake => "Power",
            SettingRow::UpdatesVersion | SettingRow::UpdatesAuto => "Updates",
            SettingRow::EditorFontSize | SettingRow::EditorLineHeight => "Font",
            SettingRow::ShowRootFolder => "Explorer",
            SettingRow::CodeIndex => "Code index",
            SettingRow::CleanOnSave => "Saving",
            SettingRow::Language | SettingRow::Extensions => "Languages",
            SettingRow::Theme
            | SettingRow::LightTheme
            | SettingRow::DarkTheme
            | SettingRow::UiSize => "Theme",
            SettingRow::SidebarIds => "Sidebar",
            SettingRow::FontFamily | SettingRow::FontSize => "Terminal font",
            SettingRow::CustomAgents => "Custom agents",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SettingRow::Notify => "Notify me",
            SettingRow::NotifyAlways => "Always notify",
            SettingRow::NotifyBackground => "Notify when a background result arrives",
            SettingRow::NotifyCommand => "Run a command when a task needs you",
            SettingRow::FlagBackground => "Flag background work older than",
            SettingRow::MenuBar => "Show in menu bar",
            SettingRow::KeepAwake => "Keep the Mac awake",
            SettingRow::UpdatesVersion => "Version",
            SettingRow::UpdatesAuto => "Check for updates automatically",
            SettingRow::EditorFontSize => "Font size",
            SettingRow::EditorLineHeight => "Line height",
            SettingRow::ShowRootFolder => "Show root folder",
            SettingRow::CodeIndex => "Code index",
            SettingRow::CleanOnSave => "Clean on save",
            SettingRow::Language => "Language",
            SettingRow::Extensions => "Extensions",
            SettingRow::Theme => "Theme",
            SettingRow::LightTheme => "Light theme",
            SettingRow::DarkTheme => "Dark theme",
            SettingRow::UiSize => "UI size",
            SettingRow::SidebarIds => "Task ids in the sidebar",
            SettingRow::FontFamily => "Font family",
            SettingRow::FontSize => "Font size",
            SettingRow::CustomAgents => "Custom agents",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            SettingRow::Notify => "Show a system notification when a task starts to need you.",
            SettingRow::NotifyAlways => "With Notify me on, also notify while you use the app.",
            SettingRow::NotifyBackground => {
                "Also notify when an agent ends a turn that its background work started."
            }
            SettingRow::NotifyCommand => {
                "Also when a turn ends or a task is done, and with Notify me off. It gets the task \
                 id, state, stage and reason as JSON on stdin, not the title. What your command \
                 sends leaves this machine."
            }
            SettingRow::FlagBackground => {
                "Background work with no sign of life for this long goes to Needs you."
            }
            SettingRow::MenuBar => "Show waiting and running tasks in the macOS menu bar.",
            SettingRow::KeepAwake => {
                "No idle sleep while an agent works, or while the phone page is on and a task \
                 needs you. On battery, a closed lid still puts the Mac to sleep."
            }
            SettingRow::UpdatesVersion => "The running version and the last update check.",
            SettingRow::UpdatesAuto => {
                "Look up new versions 30 seconds after start, then every 6 hours."
            }
            SettingRow::EditorFontSize => {
                "The size of code in the editor and the diff, from 8 to 32."
            }
            SettingRow::EditorLineHeight => "The space between the lines of code.",
            SettingRow::ShowRootFolder => {
                "Show the task's folder as the first row of the Files tab."
            }
            SettingRow::CodeIndex => {
                "Index the code of each project for Go to Definition, usages and symbol search. \
                 It uses memory and CPU. Off: lookups stay inside the open file."
            }
            SettingRow::CleanOnSave => {
                "Trim trailing whitespace and end the file with one line break when you save."
            }
            SettingRow::Language => "Pick which syntax a custom extension uses.",
            SettingRow::Extensions => "Extra extensions of the language, comma separated, as phpx.",
            SettingRow::Theme => "Follow the system, or always light or dark.",
            SettingRow::LightTheme => "The theme used when the app is light.",
            SettingRow::DarkTheme => "The theme used when the app is dark.",
            SettingRow::UiSize => "Text and row size of the whole app.",
            SettingRow::SidebarIds => "Show each task's id ahead of its title in the sidebar.",
            SettingRow::FontFamily => "The font of the terminals. Empty uses the built-in Lilex.",
            SettingRow::FontSize => "The size of the terminal font, from 8 to 32.",
            SettingRow::CustomAgents => "Run an agent with your own command.",
        }
    }

    /// Other words a person may search for.
    fn keywords(self) -> &'static str {
        match self {
            SettingRow::Notify => "notifications alert",
            SettingRow::NotifyAlways => "notifications alert focused active",
            SettingRow::NotifyBackground => "notifications alert subagent loop cron result",
            SettingRow::NotifyCommand => {
                "notifications alert shell script hook webhook phone push ntfy slack"
            }
            SettingRow::FlagBackground => "hung stuck subagent loop cron needs you quiet",
            SettingRow::MenuBar => "menu bar status item tray top icon count",
            SettingRow::KeepAwake => "power energy caffeinate lid phone",
            SettingRow::UpdatesVersion => "update version release check now",
            SettingRow::UpdatesAuto => "update version release automatically",
            SettingRow::EditorFontSize => "editor font size code diff text bigger smaller",
            SettingRow::EditorLineHeight => {
                "editor font line height spacing code diff comfortable standard"
            }
            SettingRow::ShowRootFolder => {
                "editor explorer files tree root folder workspace worktree project"
            }
            SettingRow::CodeIndex => "editor symbols declaration jump ram performance",
            SettingRow::CleanOnSave => "editor file trailing whitespace newline line break format",
            SettingRow::Language => "editor type association syntax highlight icon custom php",
            SettingRow::Extensions => "editor extension association custom phpx php",
            SettingRow::Theme => "dark light system colors",
            SettingRow::LightTheme => {
                "color scheme colors ayu catppuccin latte github gruvbox rose pine dawn solarized"
            }
            SettingRow::DarkTheme => {
                "color scheme colors ayu catppuccin mocha dracula github gruvbox nord rose pine \
                 solarized tokyo night"
            }
            SettingRow::UiSize => "compact large zoom",
            SettingRow::SidebarIds => "task id key",
            SettingRow::FontFamily | SettingRow::FontSize => "terminal font",
            SettingRow::CustomAgents => "agent cli program model",
        }
    }
}

/// The groups of an app page: (title, rows). The Agents page draws its own lists, so its one
/// row shows in the results only.
pub fn page_groups(page: &SettingsPage) -> Vec<(&'static str, Vec<SettingRow>)> {
    if !matches!(
        page,
        SettingsPage::General | SettingsPage::Appearance | SettingsPage::Editor
    ) {
        return Vec::new();
    }
    let mut groups: Vec<(&'static str, Vec<SettingRow>)> = Vec::new();
    for row in SettingRow::ALL
        .into_iter()
        .filter(|row| row.available() && &row.page() == page)
    {
        match groups.last_mut() {
            Some((title, rows)) if *title == row.group() => rows.push(row),
            _ => groups.push((row.group(), vec![row])),
        }
    }
    groups
}

/// What a search finds: rows of the app's pages, then projects as (id, name).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchResults {
    pub rows: Vec<SettingRow>,
    pub projects: Vec<(String, String)>,
}

impl SearchResults {
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty() && self.projects.is_empty()
    }
}

/// The rows found, by page in nav order: (page, its title, rows in the order found).
pub fn results_groups(found: &SearchResults) -> Vec<(SettingsPage, &'static str, Vec<SettingRow>)> {
    [
        (SettingsPage::General, "General"),
        (SettingsPage::Appearance, "Appearance"),
        (SettingsPage::Editor, "Editor"),
        (SettingsPage::Agents, "Agents"),
    ]
    .into_iter()
    .filter_map(|(page, title)| {
        let rows: Vec<SettingRow> = found
            .rows
            .iter()
            .copied()
            .filter(|row| row.page() == page)
            .collect();
        (!rows.is_empty()).then_some((page, title, rows))
    })
    .collect()
}

/// The line under the Results title.
pub fn results_summary(found: &SearchResults, query: &str) -> String {
    let count = found.rows.len() + found.projects.len();
    let noun = if count == 1 { "match" } else { "matches" };
    format!(
        "{count} {noun} for \u{201c}{}\u{201d} \u{b7} the controls work here",
        query.trim()
    )
}

/// The Results page when nothing matches.
pub fn no_match_text(query: &str) -> String {
    format!("No settings match \u{201c}{}\u{201d}", query.trim())
}

const PROJECT_KEYWORDS: &str = "project stages issues json pipeline send back limit";

/// None for an empty query: the page shows, not the results. Rows keep their page order.
pub fn search(query: &str, repos: &[Repo]) -> Option<SearchResults> {
    let query = query.trim();
    if query.is_empty() {
        return None;
    }
    let hit = |texts: &[&str]| texts.iter().any(|text| fuzzy_match(query, text).is_some());
    let rows = SettingRow::ALL
        .into_iter()
        .filter(|row| row.available())
        .filter(|row| hit(&[row.label(), row.description(), row.keywords(), row.group()]))
        .collect();
    let projects = repos
        .iter()
        .filter(|repo| hit(&[&repo.name, PROJECT_KEYWORDS]))
        .map(|repo| (repo.id.clone(), repo.name.clone()))
        .collect();
    Some(SearchResults { rows, projects })
}

/// The size after − or +: from the field when it holds a valid size, else from the saved size,
/// kept from 8 to 32.
pub fn font_size_step(field: &str, saved: Option<f32>, delta: f32) -> f32 {
    let from = size_ok(field, saved.unwrap_or(BUILT_IN_SIZE))
        .or(saved)
        .unwrap_or(BUILT_IN_SIZE);
    (from + delta).clamp(MIN_SIZE, MAX_SIZE)
}

#[cfg(test)]
#[path = "settings_rules_tests.rs"]
mod tests;
