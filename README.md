<p align="center">
  <a href="https://natamux.dev/"><img src="site/public/icon.svg" width="72" height="72" alt="Natamux"></a>
</p>

<h1 align="center">Natamux</h1>

<p align="center"><b>An agent development environment (ADE) with your project's workflow.</b></p>

<p align="center">
  Run coding agents in isolated worktrees on a workflow your project defines, follow their progress in one app, and review every change before it ships.
</p>

<p align="center">
  <a href="https://github.com/lenhatthanh20/natamux/releases/latest">Download</a> ·
  <a href="https://natamux.dev/docs/getting-started/quick-start/">Quick start</a> ·
  <a href="https://natamux.dev/docs/">Documentation</a> ·
  <a href="https://natamux.dev/#film">See it in action</a>
</p>

<p align="center">
  <a href="https://github.com/lenhatthanh20/natamux/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/lenhatthanh20/natamux?style=flat-square&label=release"></a>
  <a href="https://github.com/lenhatthanh20/natamux/actions/workflows/rust.yml"><img alt="Rust CI" src="https://img.shields.io/github/actions/workflow/status/lenhatthanh20/natamux/rust.yml?branch=main&style=flat-square&label=Rust%20CI"></a>
  <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/github/license/lenhatthanh20/natamux?style=flat-square"></a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="site/public/media/native/hero-light.webp">
    <img src="site/public/media/native/hero-dark.webp" width="100%" alt="A live Natamux task with two agent terminals and its workflow progress panel">
  </picture>
</p>

## What it does

Natamux is an agent development environment (ADE). It gives each task its own git worktree, branch, and terminal. `.natamux.json` holds the project's own workflow: a short path for a personal project, or stages, checks, and approvals for a team or a company. The workflow assigns agents to stages, runs independent work in parallel, and pauses for approvals when needed. The app brings tasks, live terminals, questions, and diffs together.

- **Keep work isolated.** Agents on different tasks never edit the same checkout.
- **Coordinate agents.** Use Claude Code, Codex, Gemini CLI, GitHub Copilot CLI, Cursor, OpenCode, Qwen Code, Factory Droid, Amp, Kimi, Goose, Aider, Crush, Cline, Kiro, Muse Code, or another terminal agent.
- **Make progress visible.** Track stages and terminals, and see what needs your attention.
- **Review before shipping.** Inspect diffs, send feedback, commit, push, and open a pull request from the task.
- **Delegate to subtasks.** A task's agent starts subtasks, hears when they finish or get stuck, and answers their questions.
- **Share the process.** Commit `.natamux.json` so the team uses the same workflow.

<table>
  <tr>
    <td width="50%" valign="top">
      <picture><source media="(prefers-color-scheme: light)" srcset="site/public/media/native/settings-light.webp"><img src="site/public/media/native/settings-dark.webp" alt="Visual workflow editor with stages, conditions, and approval settings"></picture>
      <b>Design the workflow.</b> Arrange stages, branches, and approvals.
    </td>
    <td width="50%" valign="top">
      <picture><source media="(prefers-color-scheme: light)" srcset="site/public/media/native/review-light.webp"><img src="site/public/media/native/review-dark.webp" alt="Side-by-side code diff with changed files and review actions"></picture>
      <b>Review changes.</b> Inspect the diff and respond before shipping.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <picture><source media="(prefers-color-scheme: light)" srcset="site/public/media/native/editor-light.webp"><img src="site/public/media/native/editor-dark.webp" alt="Code editor open alongside the task file tree"></picture>
      <b>Work in context.</b> Edit project files beside the task and its terminals.
    </td>
    <td width="50%" valign="top">
      <picture><source media="(prefers-color-scheme: light)" srcset="site/public/media/native/agents-light.webp"><img src="site/public/media/native/agents-dark.webp" alt="Three live agent terminal panes running separate task stages"></picture>
      <b>Follow every agent.</b> See each terminal and stage in one view.
    </td>
  </tr>
</table>

## Get started

Install the latest release:

```sh
curl -fsSL https://natamux.dev/install.sh | sh
```

On Windows, use PowerShell:

```powershell
irm https://natamux.dev/install.ps1 | iex
```

Then add a git project, create a task, and choose an agent. Natamux creates its worktree and starts the task workflow. You need git and an installed, signed-in coding agent. The apps are not signed with an Apple Developer ID or a Windows certificate; see [SECURITY.md](SECURITY.md). See the [install guide](https://natamux.dev/docs/getting-started/install/) for supported systems and setup details.

## Workflow

Start with the default stages or define your own in `.natamux.json`. A workflow can run stages side by side, route tasks by conditions, and send changes back for another review.

```text
Context → Spec → Implement → Review → Release
```

Learn how to [build a workflow](https://natamux.dev/docs/guides/workflows/) or [start a task](https://natamux.dev/docs/getting-started/quick-start/).

## On your phone

Check tasks and answer an agent from your phone, over a private network such as Tailscale. The phone opens a small web page that the daemon serves: no app store, no account. It is off by default, not available in Strict mode, and Natamux has no server of its own.

<picture><source media="(prefers-color-scheme: light)" srcset="site/public/screens/phone/list-light.webp"><img src="site/public/screens/phone/list-dark.webp" width="280" alt="The phone task list, with the tasks that need you at the top"></picture>

Set it up with the [phone guide](https://natamux.dev/docs/guides/phone/).

## Privacy

Natamux has no account or telemetry. Task data stays in the app's user data folder. Agents connect to their own providers using your sign-in. The app checks GitHub for updates only when you turn that on, and the daemon runs your `gh` to read pull request status. It sends an empty alert to a paired phone, through the push service of its browser, only when you turn alerts on there. Offline mode turns these off. See [PRIVACY.md](PRIVACY.md) for every connection. Natamux does not sandbox agents; review the [security notes](SECURITY.md) before use.

## Project

- [Documentation](https://natamux.dev/docs/)
- [Contributing](CONTRIBUTING.md) (the build setup is in [docs/dev-setup.md](docs/dev-setup.md))
- [Licensing](https://natamux.dev/docs/help/licensing/)
- [For a security review](https://natamux.dev/docs/help/security-review/)
- [Security](SECURITY.md)
- [Code signing policy](https://natamux.dev/docs/help/code-signing/)
- [License](LICENSE) · MIT
- Releases `native-beta.1` and `v1.0.0` to the last `v1.0.x` were released under GPL-3.0-or-later and stay under it. The first release after the move to MIT is MIT.
