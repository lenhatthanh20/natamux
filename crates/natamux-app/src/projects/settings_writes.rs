//! What the bottom bar and the conflict alert of Project settings do (`ProjectSettingsDialog.tsx`):
//! Save, Overwrite, Reload, Reset to default, Import and Export. Import and Export change only the
//! draft or the picked file; only Save and Overwrite write `.natamux.json`. The poll of the file
//! while the page is open lives here too.

use std::path::{Path, PathBuf};

use gpui::PathPromptOptions;
use natamux_proto::projects::repo::LoadedSettings;
use natamux_proto::stages::catalog::default_pipeline;
use serde_json::{Map, Value};
use ui::prelude::*;

use super::project_settings_page::{FILE_POLL, ProjectSettingsPage};
use super::settings_tab_rules::reset_ask;
use super::settings_text::{
    MAX_IMPORT_BYTES, base_of, commands_only_in, import_question, overwrite_question,
};
use crate::app::settings_reads::SettingsReads;
use crate::app::settings_rules::SettingsPage;
use crate::app::source::reason;
use crate::components::confirm::Confirm;
use crate::components::motion;
use crate::components::toast_rules::ToastTone;
use crate::stages::editor_draft::{format_settings, parse_draft, same_settings};
use crate::stages::editor_fields::shell_fields;
use crate::stages::editor_merge::merge_changes;

impl ProjectSettingsPage {
    /// Save and Mod+Enter: ignored while reading, saving, with problems, or with nothing changed.
    /// A broken file asks first, since the screen started from the defaults.
    pub fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(base), Some(stages)) = (&self.base, &self.stages) else {
            return;
        };
        if self.saving || self.save_blocked(cx).is_some() {
            return;
        }
        let Some(raw) = stages.editor.read(cx).raw().cloned() else {
            return;
        };
        let version = base.version.clone();
        let Some(broken) = base.broken.clone() else {
            self.send(raw, version, cx);
            return;
        };
        let path = base.path.clone();
        let this = cx.weak_entity();
        window.defer(cx, move |window, cx| {
            Confirm::new(
                "Replace the file?",
                format!(
                    "{path} has a problem, so this screen started from the defaults. Saving \
                     replaces your file. Save anyway? ({broken})"
                ),
                "Save anyway",
                move |_, cx| {
                    this.update(cx, |this, cx| this.send(raw.clone(), version.clone(), cx))
                        .ok();
                },
            )
            .sheet()
            .open_over(window, cx);
        });
    }

    /// `PUT /repos/:id/settings`. Without `version` the file is replaced even when it changed.
    fn send(&mut self, raw: Map<String, Value>, version: Option<String>, cx: &mut Context<Self>) {
        let Some(source) = self.dashboard.read(cx).source().cloned() else {
            return;
        };
        self.saving = true;
        self.saves += 1;
        self.conflict = false;
        self.problem = None;
        let answer = source.save_settings(&self.repo_id, raw, version.clone());
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            this.update(cx, |this, cx| {
                this.saving = false;
                match answer {
                    Ok(saved) => this.saved(saved.version, cx),
                    Err(error) if error.is_conflict() && version.is_some() => this.conflict = true,
                    Err(error) => this.problem = Some(reason(&error)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn saved(&mut self, version: Option<String>, cx: &mut Context<Self>) {
        // The poll must not take the page's own save for a change by someone else.
        if let Some(base) = &mut self.base {
            base.version = version;
        }
        let text = format!(
            "Saved .natamux.json of {}. Commit it to share it.",
            self.repo_name
        );
        self.dashboard.update(cx, |dashboard, cx| {
            dashboard.toast(&text, ToastTone::Success, None, cx)
        });
        if let Some(reads) = SettingsReads::global(cx) {
            let repo = self.repo_id.clone();
            reads.update(cx, |reads, cx| reads.refresh(&repo, cx));
        }
        // The page stays open: the saved file is what the draft is now compared with.
        self.reload_base(cx);
    }

    /// Reads the file again as the base of the draft, and keeps the draft.
    fn reload_base(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.dashboard.read(cx).source().cloned() else {
            return;
        };
        let fresh = source.load_settings(&self.repo_id);
        cx.spawn(async move |this, cx| {
            let Ok(fresh) = fresh.await else {
                return;
            };
            this.update(cx, |this, cx| {
                this.base = Some(base_of(&fresh));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Saves the edits over the file as it is now (`merge_changes`): keys and stages the person
    /// did not change keep the values of the new file; where both changed the same key or field,
    /// the person's value wins.
    pub(super) fn overwrite(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(base), Some(stages)) = (&self.base, &self.stages) else {
            return;
        };
        let Some(source) = self.dashboard.read(cx).source().cloned() else {
            return;
        };
        if self.saving {
            return;
        }
        let start = parse_draft(&base.text).ok();
        let Some(draft) = stages.editor.read(cx).raw().cloned() else {
            return;
        };
        // From the click on: a second click while the file is read would save twice, and the
        // second save, with the version of before the first, would show the alert again.
        self.saving = true;
        let seen = parse_draft(&format_settings(&draft))
            .map(|seen| shell_fields(&seen.steps))
            .unwrap_or_default();
        let fresh = source.load_settings(&self.repo_id);
        cx.spawn_in(window, async move |this, cx| {
            let fresh = fresh.await.ok();
            this.update_in(cx, |this, window, cx| {
                this.saving = false;
                // A file that cannot be read keeps none of its keys: the edits replace it.
                let now = fresh
                    .as_ref()
                    .map(base_of)
                    .filter(|now| now.broken.is_none())
                    .and_then(|now| parse_draft(&now.text).ok());
                let raw = match (&start, &now) {
                    (Some(start), Some(now)) => merge_changes(&start.raw, &draft, &now.raw),
                    _ => draft,
                };
                let version = fresh.and_then(|loaded| loaded.version);
                // Keys from the new file may hold commands the person never saw, and the save
                // approves them: ask first.
                let new = match parse_draft(&format_settings(&raw)) {
                    Ok(merged) => commands_only_in(&seen, &shell_fields(&merged.steps)),
                    Err(_) => Vec::new(),
                };
                if new.is_empty() {
                    this.send(raw, version, cx);
                    return;
                }
                let page = cx.weak_entity();
                Confirm::new(
                    "Overwrite the file?",
                    overwrite_question(&new),
                    "Overwrite",
                    move |_, cx| {
                        page.update(cx, |page, cx| page.send(raw.clone(), version.clone(), cx))
                            .ok();
                    },
                )
                .sheet()
                .open_over(window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Takes the file as it is now and drops the edits.
    pub(super) fn reload(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.dashboard.read(cx).source().cloned() else {
            return;
        };
        let fresh = source.load_settings(&self.repo_id);
        cx.spawn(async move |this, cx| {
            let Ok(fresh) = fresh.await else {
                return;
            };
            this.update(cx, |this, cx| this.take_file(&fresh, cx)).ok();
        })
        .detach();
    }

    /// The file as read becomes the draft and its base.
    fn take_file(&mut self, fresh: &LoadedSettings, cx: &mut Context<Self>) {
        let base = base_of(fresh);
        if let Some(stages) = &self.stages {
            let text = base.text.clone();
            stages
                .editor
                .update(cx, |editor, cx| editor.set_text(&text, cx));
        }
        self.base = Some(base);
        self.conflict = false;
        self.problem = None;
        cx.notify();
    }

    /// Checks the file every `FILE_POLL` while the window has focus; ends with the page.
    pub(super) fn poll_file(cx: &mut Context<Self>) -> gpui::Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(FILE_POLL).await;
                let tick = |this: &mut Self, cx: &mut Context<Self>| {
                    if this.shown && motion::window_active(cx) {
                        this.check_file(cx);
                    }
                };
                if this.update(cx, tick).is_err() {
                    break;
                }
            }
        })
    }

    /// Settings is open on this project's page.
    pub(super) fn is_shown(&self, cx: &App) -> bool {
        let settings = &self.dashboard.read(cx).settings;
        matches!(settings, Some(SettingsPage::Project(id)) if *id == self.repo_id)
    }

    /// The page came on screen: the file may have changed while it was away, so it is read at
    /// once. While it is away the poll stays quiet.
    pub(super) fn follow_shown(&mut self, cx: &mut Context<Self>) {
        let shown = self.is_shown(cx);
        if shown && !self.shown {
            self.check_file(cx);
        }
        self.shown = shown;
    }

    fn check_file(&mut self, cx: &mut Context<Self>) {
        self.trust.update(cx, |trust, cx| trust.reload(cx));
        if self.checking || self.saving || self.conflict || self.base.is_none() {
            return;
        }
        let Some(source) = self.dashboard.read(cx).source().cloned() else {
            return;
        };
        self.checking = true;
        let saves = self.saves;
        let fresh = source.load_settings(&self.repo_id);
        cx.spawn(async move |this, cx| {
            let fresh = fresh.await.ok();
            this.update(cx, |this, cx| {
                this.checking = false;
                if let Some(fresh) = fresh {
                    this.took_check(&fresh, saves, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// A clean draft takes a changed file; edits stay, and the alert lets the person choose. A
    /// file with the same settings in other bytes only moves the base. The
    /// base keeps the version first read, so Save cannot replace the new file unasked. `saves` is
    /// the save count when the check was sent.
    pub(super) fn took_check(
        &mut self,
        fresh: &LoadedSettings,
        saves: u32,
        cx: &mut Context<Self>,
    ) {
        let Some(base) = &self.base else {
            return;
        };
        // A save sent after the check moves the version itself; the check's file is older.
        let stale = saves != self.saves;
        if stale || self.saving || self.conflict || fresh.version == base.version {
            return;
        }
        let next = base_of(fresh);
        if next.broken.is_none() && same_settings(&next.text, &base.text) {
            // Only the bytes changed (line ends, key order, a format tool): nothing to choose.
            self.base = Some(next);
            return;
        }
        if self.dirty(cx) {
            self.conflict = true;
            cx.notify();
        } else {
            self.take_file(fresh, cx);
        }
    }

    /// Puts the default stages back in the draft, after asking. Text that cannot be read is
    /// replaced by `{}`, which is the default settings.
    pub(super) fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.stages.as_ref().map(|stages| stages.editor.clone()) else {
            return;
        };
        let ask = reset_ask(self.draft_ok(cx));
        window.defer(cx, move |window, cx| {
            Confirm::new("Reset to default", ask.question, "Reset", move |_, cx| {
                editor.update(cx, |editor, cx| match ask.text {
                    Some(text) => editor.set_text(text, cx),
                    None => editor.edit(default_pipeline(), cx),
                });
            })
            .sheet()
            .open_over(window, cx);
        });
    }

    /// Import…: a `.json` file into the draft only. A file that does not parse goes in too; the
    /// JSON tab shows its error.
    pub(super) fn import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let read = cx
                .background_executor()
                .spawn(async move { read_import(&path) })
                .await;
            this.update_in(cx, |this, window, cx| this.took_import(read, window, cx))
                .ok();
        })
        .detach();
    }

    fn took_import(
        &mut self,
        read: Result<(String, String), String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (name, text) = match read {
            Ok(read) => read,
            Err(problem) => {
                self.toast(&problem, ToastTone::Error, cx);
                return;
            }
        };
        let Some(editor) = self.stages.as_ref().map(|stages| stages.editor.clone()) else {
            return;
        };
        // A file that does not parse lists nothing; the JSON tab shows all of it.
        let fields =
            parse_draft(&text).map_or_else(|_| Vec::new(), |draft| shell_fields(&draft.steps));
        let question = import_question(&name, self.dirty(cx), &fields);
        let dashboard = self.dashboard.clone();
        let apply = move |cx: &mut App| {
            editor.update(cx, |editor, cx| editor.set_text(&text, cx));
            let said = format!("Imported {name}. Review it, then click Save.");
            dashboard.update(cx, |dashboard, cx| {
                dashboard.toast(&said, ToastTone::Info, None, cx)
            });
        };
        match question {
            None => apply(cx),
            Some(question) => {
                Confirm::new("Import settings", question, "Import", move |_, cx| {
                    apply(cx)
                })
                .sheet()
                .open_over(window, cx);
            }
        }
    }

    /// Export: the draft into a file the person picks, as `<project>.natamux.json`.
    pub(super) fn export(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(raw) = self
            .stages
            .as_ref()
            .and_then(|stages| stages.editor.read(cx).raw().cloned())
        else {
            return;
        };
        let text = format!("{}\n", format_settings(&raw));
        let home = std::env::var_os("HOME").map_or_else(PathBuf::new, PathBuf::from);
        let name = format!("{}.natamux.json", self.repo_name);
        let path = cx.prompt_for_new_path(&home, Some(&name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = path.await else {
                return;
            };
            let target = path.clone();
            let written = cx
                .background_executor()
                .spawn(async move { std::fs::write(&target, text) })
                .await;
            this.update(cx, |this, cx| match written {
                Ok(()) => {
                    let said = format!("Exported {}.", file_name(&path));
                    this.toast(&said, ToastTone::Success, cx);
                }
                Err(error) => {
                    let said = format!("Could not write {}: {error}", file_name(&path));
                    this.toast(&said, ToastTone::Error, cx);
                }
            })
            .ok();
        })
        .detach();
    }
}

impl ProjectSettingsPage {
    /// Import and Export say how they went in a toast; the alerts are for the file.
    fn toast(&self, text: &str, tone: ToastTone, cx: &mut Context<Self>) {
        self.dashboard
            .update(cx, |dashboard, cx| dashboard.toast(text, tone, None, cx));
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

/// The name and text of an import, or why it cannot be read.
fn read_import(path: &Path) -> Result<(String, String), String> {
    let name = file_name(path);
    let size = std::fs::metadata(path).map_or(0, |meta| meta.len());
    if size > MAX_IMPORT_BYTES as u64 {
        return Err(format!("{name} is too big for a settings file."));
    }
    let text = std::fs::read_to_string(path).map_err(|_| format!("Could not read {name}"))?;
    Ok((name, text))
}
