---
name: manual-test
description: Test a branch's CI build of the Natamux app on the owner's Mac in a sandbox - fetch the build, start a second app, click, type, shoot and judge each manual case, write manual-test.md. Use for "manual test", "test tay", "try the branch on localhost", and in the Manual test stage.
---

# Manual test

Background and setup: `docs/manual-testing.md`.

## Never

- Build anything: no `cargo`, `pnpm`, `node`, `npm`, `npx`, Docker builds. The app comes from CI.
- Touch the owner's real Natamux: its window, pid, app folder or daemon. Input goes only to the pid in `<sandbox>/app.pid`.
- Use `rm`. Use `trash`.

## Flow

1. `scripts/manual-test.sh fetch <branch>` (or `fetch --run <id>`). No passed `app-macos`: add the PR label `manual test`, push, wait for CI.
2. `scripts/manual-test.sh repo`.
3. `scripts/manual-test.sh start --agent fake` (or `--agent real`, `--size WxH`, `--theme light|dark`, `--fake-daemon`).
4. `pid=$(cat <sandbox>/app.pid)`; wait until `/usr/bin/swift scripts/manual-test-input.swift window $pid` prints a window.
5. One loop per case (below).
6. `scripts/manual-test.sh clean`. Always, also after a failure or an error.

Sandbox: `$TMPDIR/natamux-manual/<branch slug>`, or `NATAMUX_MANUAL_DIR`. `start` prints the log path.

## Loop per case

1. Act: `click <pid> <x> <y>`, `type <pid> <text>`, `key <pid> <chord>` (`manual-test-input.swift`). Points are relative to the window.
2. `shot <pid> <dir>/manual-shots/<case>-<n>.png`, where `<dir>` is the task folder (`.natamux-task`).
3. Read the PNG. Compare with the case's `Expected`. Also check files or `natamux` output in a sandbox terminal when the case says so.
4. Write one row to `<dir>/manual-test.md`: case id, Pass or Fail, what was seen, shot path.

- Find click points from the last shot: window points = pixels / 2 on a Retina screen.
- An event the app ignores: retry once with `--front`. It refuses when another app's window is in front; then stop and record the case as blocked.
- Shot window points: the shot is 2x the window points. A shown image may be scaled; map back with the scale note, then divide by 2.
- Click ignored, hover works: do not block yet. Prove the input path first.
  - Click a control you know works (a sidebar row, the top `+` menu) with `--front`.
  - Known controls work, but the target does not: the target is a product bug. Record Fail with shots. Do not record Blocked.
  - Nothing works: record Blocked and why.
- Open dialogs by the top `+` menu when a screen button ignores the click, and note that route in the result.
- Before a case: read the full list of controls on the screen. Test each route to the same dialog (button, key, menu) as its own case.

## Rules

- Mouse first. Type only into a text box you just clicked. Never type while a task terminal has focus, unless the case is about the terminal.
- UI cases: run in light and dark, at two window sizes (`restart` with other `--theme` / `--size`).
- `--agent real` only when the case says `Agent: real`. It uses the owner's Claude Code login and costs tokens.
- A failed case keeps its shots. Write steps, seen, expected and shot path under `## Failures`.
- `start` refuses while the sandbox app runs: `stop` or `restart` first.
- Errors from the scripts are results too: record them, then `clean`.
