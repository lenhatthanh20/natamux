# Manual testing

An AI agent tests a branch of Natamux on the owner's Mac: it starts the branch's app in a sandbox, clicks, types, takes screenshots and judges each result. The owner does not watch. The agent's steps are in `.claude/skills/manual-test/SKILL.md`.

## Why a CI build and a sandbox

- `cargo`, `pnpm` and `node` never run on the owner's Mac ([Development setup](dev-setup.md)). CI already builds and attests the macOS app of a branch (job `app-macos`, artifact `natamux-app-macos-arm64`). The test uses that build and checks its attestation first.
- The owner's own Natamux runs the agents, so the test app must not touch it. `NATAMUX_APP_DIR` moves the app's whole folder (data, daemon, `daemon-token`, `daemon-port`, view state, logs) into the sandbox. The test app starts its own daemon on another port. Its task terminals inherit the variable, so `natamux` in them talks to the sandbox daemon.
- `HOME` stays the real one, so a real Claude Code login works in the test app.
- The machine settings file (`/Library/Application Support/Natamux/settings.json`) does not move. It is an admin file for the whole Mac.

## One-time setup

| Need | Check |
|---|---|
| GitHub CLI, signed in | `gh auth status` |
| `trash` on the `PATH` | `command -v trash` (built into recent macOS; else `brew install trash`) |
| Accessibility for the app that runs the agent (your Natamux, or the terminal) | System Settings → Privacy & Security → **Accessibility**. Without it, `click`, `type` and `key` stop with an error that says so |
| Screen Recording for the same app | System Settings → Privacy & Security → **Screen & System Audio Recording**. Without it, `shot` fails |

## The flow

```sh
scripts/manual-test.sh fetch <branch>     # or: fetch --run <run id>
scripts/manual-test.sh repo               # a throwaway git repository
scripts/manual-test.sh start --agent fake --size 1280x800 --theme light
# drive and check each case, see below
scripts/manual-test.sh clean              # stop, then move the sandbox to the Trash
```

| Command | What it does |
|---|---|
| `fetch <branch>` | Finds the newest `rust.yml` run of the branch whose `app-macos` job passed, downloads only `natamux-app-macos-arm64`, checks it with `gh attestation verify`, and unzips `Natamux.app` into the sandbox. Prints the run id and commit |
| `fetch --run <id>` | The same for one run. It must be a `rust.yml` run of `lenhatthanh20/natamux`, not of a fork |
| `repo` | `<sandbox>/repo`: one commit and a small `.natamux.json`. Tests never change a real project |
| `start` | Starts the sandbox app in the background. Flags: `--agent fake` (default) or `real`, `--fake-daemon`, `--size WxH`, `--theme light\|dark`. Removes `CLAUDE*` and every `NATAMUX_*` of the calling shell first. Pid in `<sandbox>/app.pid`, log in `<sandbox>/app.log` |
| `restart` | `stop`, then `start` with the same flags. For resume cases |
| `stop` | Ends only the sandbox app (checked by its path) and its daemon |
| `clean` | `stop`, then moves the sandbox to the Trash |

The sandbox is `$TMPDIR/natamux-manual/<branch of this checkout>`, or `NATAMUX_MANUAL_DIR` (an absolute path). The script refuses a sandbox that would be the real app folder or inside it.

A branch has an `app-macos` build only when the app changed, or when its PR has the GitHub label `manual test`. Add the label and push to get one.

### Drive the window

```sh
swift=(/usr/bin/swift scripts/manual-test-input.swift)
pid=$(cat "$sandbox/app.pid")
"${swift[@]}" window $pid                 # id, x, y, width, height
"${swift[@]}" shot $pid /tmp/m1.png       # this window only, never the full screen
"${swift[@]}" click $pid 120 48 [--right] [--double]
"${swift[@]}" type $pid "Xin chào"
"${swift[@]}" key $pid cmd-k              # escape, enter, shift-tab, f7, ...
```

- Points are relative to the window's top-left corner.
- Events go to the app's pid, so your keyboard focus stays where it is.
- If the app ignores an event sent that way, add `--front`: the window comes to the front, the event is posted globally, and the cursor goes back after a click. It refuses when the front window then belongs to another process, so input never reaches another app. With `--front` the cursor can move during a run.

## Two agent modes

| Mode | How | Catches | Misses |
|---|---|---|---|
| `fake` | `scripts/fake-agent.sh` through `NATAMUX_CLAUDE_COMMAND`. Fast, free | Flows, stages, checks, gates, UI | Real TUI output, real hooks, resume |
| `real` | Claude Code as installed, with your login. Costs tokens | Terminal with a real TUI (repaint, resize, lost or repeated text), permission prompt, Notification and Stop hooks, resume and transcript after a restart, the statusline | — |

The fake agent goes wrong on purpose with marks in the task title: `[miss-section]`, `[no-commit]`, `[no-done]`, `[ask]`. See [End-to-end test of task stages](e2e-stages-test.md).

## The Manual test stage

A task with the label `manual test` gets manual cases in **Test spec** (`## Manual cases` of `test-spec.md`), opens its PR with the GitHub label `manual test`, and runs a **Manual test** stage after **Review**. The stage waits for `rust-ok` of the PR's head, runs the cases with this flow, writes `manual-test.md`, and either passes or sends the task back to Implement. A red `rust-ok` sends it back before any case runs. A task without the label runs as before.

The pipeline picks the stage with a branch path whose condition is `{ "type": "label", "label": "manual test" }` (see the Condition table of the configuration reference). The label is checked when the task reaches the branch.

## Limits

- macOS only. No Windows or Linux manual tests.
- No real GitHub pushes, issues or PRs from the sandbox repository.
- `--front` input can move the cursor and take the front window for a moment.
- The test app is not signed or notarized, like any branch build.
