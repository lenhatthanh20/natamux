# The phone page

The daemon can serve a small web page for a phone on the user's private network. It is off by default. There is no app store app and no Natamux server.

## Set up

A person does this in the app, or in a terminal outside a task. The token of a task gets 403.

1. Connect the phone and the computer with Tailscale (or Headscale, WireGuard). On a work computer, ask IT first.
2. Open **Settings > Phone**, copy the `tailscale serve` command and run it once.
3. Turn **Phone page** on and add the host name, such as `mac.tail1234.ts.net`, to **Allowed host names**.
4. Click **Pair phone**. Open the address on the phone and type the code. It works once, for 5 minutes.

The same with commands: `natamux mobile on --host mac.tail1234.ts.net`, `natamux mobile pair`, `natamux mobile devices`, `natamux mobile off`.

## What it can do

- List the open tasks that have a workspace, the ones that need the user first.
- Show the last 300 lines of each terminal, and the stage files.
- List the files the task's branch changed against its base, with the lines added and removed (**Files** tab, **Changes**). It does not show their code or a diff.
- Show the pull request of the open task and its checks, with a link to it. The state is as old as the last answer from GitHub, which needs the app open.
- Reply to an agent, answer a question of a subtask, approve a stage that waits, or send it back.
- Stop the turn of a working Codex: one Esc, after a confirm. The button shows only while the Codex on screen works. Other agents have none, because no hook of theirs reports that Esc ended the turn.
- Start a task in a project that is approved on the computer.
- Alert the phone while the page is closed, when a task has waited for the user for 3 minutes. Off by default, one switch per phone: **This phone > Alert me when a task waits**. On an iPhone the page must be on the home screen. The alert says only "A task needs you" and goes through the push service of the browser (Apple, Google, Mozilla or Microsoft).
- Keep an unsent reply for each task and terminal until the page is reloaded, and keep the open task on screen when it becomes Done or Cancelled.

It cannot delete tasks, edit files, type keys, use git, or change settings. An alert names no task; the user's own command can (**Settings > General > Run a command when a task needs you**).

## Problems

- No answer: the computer may sleep. On macOS, **Settings > General > Keep the Mac awake** holds off idle sleep while an agent works, or while the phone page is on and a task needs the user. A closed lid on battery still sleeps.
- Lost phone: **Settings > Phone > Paired phones > Revoke**.
- Strict mode keeps the page off.
- No alert: the page must be on, the computer awake, and `network.egress` `open`. `mobile/audit.log` in the data folder has an `alert` line for each one sent.
- 5 wrong codes: pairing is closed for 60 seconds.
- 403 on the phone: the host name is not in **Allowed host names**, or the request came through `tailscale funnel`, which is refused.
- After an update of the app, reload the page on the phone.
