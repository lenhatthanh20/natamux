//! `setup-script.ts`: a repository can hold a script that prepares a new workspace (install
//! packages, copy env files). It runs in the first terminal of the task, so its output can be read
//! there.

use std::path::Path;

pub const SETUP_SCRIPT: &str = ".natamux-setup";
pub const SETUP_SCRIPT_WINDOWS: &str = ".natamux-setup.ps1";
/// The other end of it: runs before the worktree is removed (`cleanup_script`).
pub const CLEANUP_SCRIPT: &str = ".natamux-cleanup";
pub const CLEANUP_SCRIPT_WINDOWS: &str = ".natamux-cleanup.ps1";
/// The task event of a setup script that did not run: the project's commands are not approved.
pub const WORKSPACE_WARNING_EVENT: &str = "workspace.warning";
pub const SETUP_SKIPPED: &str = "Setup script skipped: repo commands are not approved";

/// The terminal title the command line sets when the script ended, with the exit code after a
/// space, so the daemon sees the end in the output.
pub const SETUP_ENDED_TITLE: &str = "natamux-setup-ended";

/// The command line that runs the setup script of a worktree, or None when it has none. A
/// failed script ends with a line that names the task and the exit code.
pub fn setup_command(worktree: &Path, task_id: &str, windows: bool) -> Option<String> {
    let failed = format!("Natamux: the setup script of {task_id} failed with exit code");
    if windows {
        // A script that throws, and Ctrl+C, end the whole line but for the `finally`. Inside a
        // `try`, an error of one statement that PowerShell would step over ends the script too.
        return regular_file(&worktree.join(SETUP_SCRIPT_WINDOWS)).then(|| {
            format!(
                "$global:LASTEXITCODE = 0; $code = 1; try {{ & ./{SETUP_SCRIPT_WINDOWS}; \
                 $ok = $?; $code = $(if ($ok) {{ 0 }} elseif ($LASTEXITCODE) {{ $LASTEXITCODE }} \
                 else {{ 1 }}) }} finally {{ if ($code) {{ \
                 Write-Host \"{failed} $code\" -ForegroundColor Red }}; \
                 $Host.UI.RawUI.WindowTitle = \"{SETUP_ENDED_TITLE} $code\" }}"
            )
        });
    }
    // Inside `sh -c`, so `$?` also works when the shell of the terminal is fish. The trap lets
    // the line after a script that Ctrl+C ended run.
    regular_file(&worktree.join(SETUP_SCRIPT)).then(|| {
        format!(
            "sh -c 'trap : INT; sh ./{SETUP_SCRIPT}; code=$?; \
             [ $code -eq 0 ] || echo \"{failed} $code\"; \
             printf \"\\033]2;{SETUP_ENDED_TITLE} %s\\007\" $code'"
        )
    })
}

/// A link could point somewhere else between the trust check and the run, so only a regular
/// file runs.
pub fn regular_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file())
}

#[cfg(test)]
mod tests {
    use natamux_git::test_support::TempDir;

    use super::*;

    #[test]
    fn runs_the_script_with_sh_when_the_worktree_has_one() {
        let folder = TempDir::new("setup");
        assert_eq!(setup_command(folder.path(), "T-1", false), None);

        std::fs::write(folder.path().join(SETUP_SCRIPT), "pnpm install\n").unwrap();

        assert_eq!(
            setup_command(folder.path(), "T-1", false).as_deref(),
            Some(
                "sh -c 'trap : INT; sh ./.natamux-setup; code=$?; [ $code -eq 0 ] || echo \
                 \"Natamux: the setup script of T-1 failed with exit code $code\"; \
                 printf \"\\033]2;natamux-setup-ended %s\\007\" $code'"
            )
        );
    }

    #[test]
    fn runs_the_power_shell_script_on_windows() {
        let folder = TempDir::new("setup");
        std::fs::write(folder.path().join(SETUP_SCRIPT), "pnpm install\n").unwrap();
        assert_eq!(setup_command(folder.path(), "T-1", true), None);

        std::fs::write(folder.path().join(SETUP_SCRIPT_WINDOWS), "pnpm install\n").unwrap();
        let line = setup_command(folder.path(), "T-1", true).unwrap();
        assert!(line.contains("& ./.natamux-setup.ps1; $ok = $?;"));
        assert!(line.contains("setup script of T-1 failed with exit code $code"));
        assert!(line.ends_with("WindowTitle = \"natamux-setup-ended $code\" }"));
    }

    // A regression test: a script that threw ended the line before it told of its end, so the
    // agent of a subtask waited for ever.
    #[cfg(windows)]
    #[test]
    fn tells_the_end_of_a_power_shell_script_that_throws() {
        let folder = TempDir::new("setup");
        for (script, code) in [
            ("Write-Output ok", 0),
            ("exit 7", 7),
            ("throw 'no registry'", 1),
            ("$ErrorActionPreference = 'Stop'; Get-Item ./none", 1),
            ("[int]'x'\nexit 7", 1),
        ] {
            std::fs::write(folder.path().join(SETUP_SCRIPT_WINDOWS), script).unwrap();
            let line = setup_command(folder.path(), "T-1", true).unwrap();
            // The title is no output, so the test prints it.
            let line = line.replace("$Host.UI.RawUI.WindowTitle =", "Write-Host");

            let output = std::process::Command::new("powershell.exe")
                .args(["-NoProfile", "-NonInteractive"])
                .args(["-ExecutionPolicy", "Bypass", "-Command", &line])
                .current_dir(folder.path())
                .output()
                .unwrap();

            let shown = String::from_utf8_lossy(&output.stdout);
            let mark = format!("natamux-setup-ended {code}");
            assert!(shown.contains(&mark), "{script}: {shown}");
            let failed = format!("setup script of T-1 failed with exit code {code}");
            assert_eq!(shown.contains(&failed), code != 0, "{script}: {shown}");
        }
    }

    // A regression test: a failed script did not name the task or its exit code (M49).
    #[cfg(unix)]
    #[test]
    fn names_the_task_and_the_exit_code_of_a_failed_script() {
        let folder = TempDir::new("setup");
        std::fs::write(folder.path().join(SETUP_SCRIPT), "exit 7\n").unwrap();
        let line = setup_command(folder.path(), "T-1", false).unwrap();

        let output = std::process::Command::new("sh")
            .args(["-c", &line])
            .current_dir(folder.path())
            .output()
            .unwrap();

        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "Natamux: the setup script of T-1 failed with exit code 7\n\
             \x1b]2;natamux-setup-ended 7\x07"
        );
    }

    // A regression test: a linked script was run through the link.
    #[cfg(unix)]
    #[test]
    fn never_runs_a_script_that_is_a_link() {
        let folder = TempDir::new("setup");
        let target = folder.path().join("real-setup");
        std::fs::write(&target, "pnpm install\n").unwrap();
        std::os::unix::fs::symlink(&target, folder.path().join(SETUP_SCRIPT)).unwrap();
        std::os::unix::fs::symlink(&target, folder.path().join(SETUP_SCRIPT_WINDOWS)).unwrap();

        assert_eq!(setup_command(folder.path(), "T-1", false), None);
        assert_eq!(setup_command(folder.path(), "T-1", true), None);
    }
}
