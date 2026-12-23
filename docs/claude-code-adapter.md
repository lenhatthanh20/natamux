# Claude Code adapter

How Natamux learns what a Claude Code session is doing, without reading the terminal.

Facts below come from the Claude Code docs (`code.claude.com/docs/en/hooks` and `hooks-guide`), read on 2026-10-08. Claude Code changes fast: re-check the docs before changing the adapter.

## What Claude Code gives us

- **Hooks** run at points in a session. They live in `~/.claude/settings.json`, `.claude/settings.json`, `.claude/settings.local.json`, in a plugin, or in the JSON given with `claude --settings`.
- A hook can be of type `command`, `http`, `mcp_tool`, `prompt` or `agent`. An **`http` hook** POSTs the same JSON a command hook would get on stdin, to a URL. Header values may use `$VAR` from the environment, but only for variables listed in `allowedEnvVars`.
- A hook that cannot reach its endpoint, or gets a non-2xx answer, is a non-blocking error. Claude Code goes on.
- Every hook gets `session_id`, `cwd` (the directory the session started in), `transcript_path`, `hook_event_name` and `permission_mode`. `agent_id` is added inside a subagent; the main thread sends none (docs read again on 2026-12-23). The hook schema text in Claude Code 2.1.356 says the same, also for `--agent` sessions, and says to use this field to tell the two apart.
- `PostToolUseFailure` fires when a tool that started fails. It does not fire for a denied permission. `PermissionRequest` has no `tool_use_id`, so a request cannot be matched to the end of its call.
- `Stop` fires **whenever Claude finishes responding, not only when a task is done**. It does not fire when the user interrupts: Claude Code 2.1.335 and later fire `Interrupt` then. An API error fires `StopFailure` instead.
- `Interrupt` ([docs](https://code.claude.com/docs/en/hooks#interrupt), read 2026-12-23) fires when an interrupt ends the turn of the main conversation. It has `source` (`user`, `session`, `system`), `reason` (`stop`, `permission_denied`, `rewind`, `other`) and an optional `via`, but no list of background work. It does not fire while Claude Code exits, nor when Ctrl+Enter sends a queued message.
- `Stop` also gets `background_tasks` (work still in flight: `shell`, `subagent`, `monitor`, `workflow` and more, each with `type`, `status`, `description`, and `command` for a shell) and `session_crons` (scheduled prompts of the session). The docs (read 2026-10-11) say they tell "session is done" from "session is paused waiting for background work to wake it back up". Both are missing in older versions.
- `Notification` has a `notification_type`. Among them: `permission_prompt` (an approval waited about six seconds), `idle_prompt` (Claude finished about 60 seconds ago and nobody typed), `elicitation_dialog`, `agent_needs_input`.
- `PermissionRequest` fires when Claude Code is about to ask for permission, so it is faster than the `permission_prompt` notification.

## How the events map to a task

| Hook | Task is | Event sent | Result |
|---|---|---|---|
| `UserPromptSubmit` | draft | `task.readied`, `agent.started` | running |
| `UserPromptSubmit` | ready | `agent.started` | running |
| `UserPromptSubmit` | needs input or in review | `agent.resumed` | running |
| `UserPromptSubmit` | failed | `agent.resumed` | running (the session goes on after an API error) |
| `PermissionRequest` | running | `agent.asked` | needs input |
| `Notification` (`permission_prompt`, `elicitation_dialog`, `agent_needs_input`) | running | `agent.asked` | needs input |
| `PreToolUse` of `AskUserQuestion` | running | `agent.asked` | needs input (its dialog of options waits) |
| `PostToolUse`, `PostToolUseFailure` | needs input from a hook | `agent.resumed` | running (the permission was answered) |
| `PostToolUse`, `PostToolUseFailure` of the main thread or a subagent that did not ask | needs input from a hook | none | needs input: the one that asked still waits |
| `SubagentStop` of the subagent that asked | needs input from a hook | `agent.resumed` | running: its permission was denied, or it was stopped |
| `SubagentStop` | any other | none | unchanged |
| `UserPromptSubmit` that background work sent | needs input for an answer, or from a hook of a subagent | none | needs input: the user did not answer |
| `PreToolUse` | needs input from a hook | none | needs input: it can fire before the permission card |
| `PreToolUse`, `PostToolUse`, `PostToolUseFailure` | needs input for an answer | none | needs input: `natamux ask` returns at once, so a tool after it is no answer |
| `PostToolUse`, `PostToolUseFailure` of a Bash call that ran `natamux ask` | any | none, not logged | unchanged: the CLI already asked, and the end of the call is no answer (T-0304) |
| `PreToolUse`, `PostToolUse`, `PostToolUseFailure` | failed | `agent.resumed` | running (the agent works again) |
| `PreToolUse` | any | none (a sign of life) | unchanged; the tool and its file or command become the task's one-line summary, such as "Edit src/a.ts" |
| `Stop` whose `last_assistant_message` ends on a question | running or idle | `agent.asked` (the question in `message`) | needs input |
| `Stop` whose `last_assistant_message` ends on a question | needs input from a hook | `agent.resumed`, `agent.asked` | needs input, for the answer |
| `Stop` with no background work | running | `agent.finished` (payload `lastMessage`) | idle; the app still rings "Finished its turn" |
| `Stop` with background work | running | `agent.waiting` | running |
| `Stop` with only scheduled prompts left | running | `agent.finished` (payload `scheduled`) | idle; the cron is kept |
| `Stop` on a question, background work or not | running | `agent.asked` (with `waitingFor`) | needs input; the work runs on |
| `Stop` with no question | needs input from a hook | `agent.resumed`, `agent.finished` (or `agent.waiting`) | idle (or running): a denied permission leaves no tool hook, so the turn end ends the wait |
| `Stop` with no question, whose `background_tasks` list the subagent that asked | needs input from a hook | none | needs input: the subagent waits on |
| `Stop` (any) | needs input for an answer | none | needs input: a turn end does not answer a question |
| `Interrupt` | running | `agent.finished` | idle: the user stopped the turn with Esc |
| `Interrupt` | needs input from a hook | `agent.resumed`, `agent.finished` | idle: Esc at a permission prompt |
| `Interrupt` | needs input for an answer | none | needs input |
| `StopFailure` | running | `agent.failed` | failed |
| `StopFailure` | needs input | `agent.resumed`, `agent.failed` | failed |

A question is the last line of `last_assistant_message` (markdown such as `**` around it dropped) ending in `?` or `？`. A list of options at the end (`1. `, `2) `, `- `, `* `, `a) `) is skipped first, so "Which one?" followed by its options counts. A question in the middle of the message, or one without a question mark, counts as none: the task is then idle, and stays unseen until you open it, so a missed question is not lost. Codex's `Stop` has the same field and follows the same rule. Every agent's after-tool hook of a shell command that runs `natamux ask` is dropped.

**The last line.** A plain turn end keeps the last line with words of `last_assistant_message` as `lastMessage` in `agent.finished`: no escapes, secrets masked by `redact_text`, then cut to 200 UTF-16 units (`last_line` in `natamux-agents/src/hooks.rs`). Not in the `agent.resumed` before it, nor in `agent.waiting`. A turn with `natamux done` logs no `agent.finished`, so it keeps no line. The Activity list shows it, and the notice of an idle subtask quotes it in the data frame. Codex's `Stop` follows the same rule; no other agent was seen to send the field.

**Two kinds of needs input.** The daemon keeps, for each terminal, whether its needs input came from a hook (`PermissionRequest`, a `Notification`, `PreToolUse` of `AskUserQuestion`, and the same hooks of other agents). That wait ends when the one that asked works again, or ends (see "Who asked"). Any other needs input (`natamux ask`, a turn that ended on a question, a send back over the limit, or one from before a restart) waits for an answer: only a prompt, Answer or a stage action ends it.

**Who asked.** The main thread or a subagent can wait for a permission while the others work on. The adapter puts `agent_id` in the event's payload as `agentId`, so `agent.asked` keeps who asked, also over a restart. Only the one that asked ends the wait:

- **A subagent asked.** Its next finished tool ends the wait (the answer was yes), and so does its `SubagentStop` (it was denied, or stopped). A `Stop` of the main thread ends it only when `background_tasks` does not list the subagent any more: a subagent in the background works on after that turn. The adapter puts the ids of the listed work in the payload as `running`; the id of a subagent there is its `agent_id`.
- **The main thread asked.** A `PermissionRequest` or `PreToolUse` without an id is of the main thread. Its next finished tool or its `Stop` ends the wait.
- **Unknown.** A `Notification`, a terminal bell or a wait the daemon raised does not say who asked, so any finished tool and any `Stop` ends it. The `permission_prompt` notification that follows a request names no agent; it is dropped while the task waits, so it does not replace who asked.

A prompt of the user, `Interrupt` and `StopFailure` end the wait whoever asked. A prompt that background work sent (`wake: background`) ends only a wait of the main thread or an unknown one. A second request while the task waits is dropped, so the end of the first one shows the task as running.

Everything else is ignored and not logged, so the event log does not fill with calls that change nothing. `idle_prompt` is ignored: `Stop` already moved the task to idle or needs input.

**A choice to know about:** `Stop` fires after every answer. A turn that ends on a question puts the task in needs input; any other turn end puts it in idle, and the desktop app rings "Finished its turn" so you can read the report. The Dock counts that idle task until you open it. A task that waits for an answer (`natamux ask`, a question) keeps waiting at a turn end; a hook's wait (a permission) ends with it. The stage is done only when the agent runs `natamux done`; the daemon drops the `Stop` or `Interrupt` that follows that report, runs the checks, and the stage then waits for approval ("in review") or moves on. A person can also mark the stage as done, or type the next prompt, which resumes it.

**Resume after a restart.** Quitting the app ends every agent. A task keeps its state, except a stage whose turn was cut. The agent of a stage starts again in that stage's terminal in two cases:

- When the daemon starts, after it listens: each stage that is `running`, `needs-input` or `review`, when its shell still had its agent (see the list of open shells below). A stage that was `running` waits for the person now, see "A turn that a restart cut" below. Every other stage keeps its state; a stage in review moves to running only when you type to the agent. A task no agent was started for, whose agent Natamux cannot launch, or whose agent the person quit before the app closed, is left alone; **Resume** starts it.
- When a person clicks **Resume** (or sends `agent.resumed` from the CLI or the API) and no agent runs in the stage's terminal.

**A turn that a restart cut.** The agent comes back at its prompt, so a stage that is still `running` once its agent started again on its session would look at work with nothing going on. The daemon records `agent.interrupted` for it and asks the owner (`agent.asked` with that `reason`), which moves the stage to `needs-input` and shows **Resume**. Nothing is typed before that click: a Claude Code before 2.1.335 sends no hook when a person stops a turn with Esc, so a stopped turn can look the same as a cut one. The click types one of these to the agent, or starts it again with that prompt when it is gone:

- `Natamux restarted and cut your turn. Check whether your last action completed, then go on.`
- For a stage that waited for background work (`backgroundSince`, and `agent.waiting` is the last thing its agent did; `background: true` in the event): `Natamux restarted, and the background work you waited for is gone. Check what it finished, start it again if you still need it, then go on.`

The text waits while the terminal is not free, see "When Natamux types to an agent that runs" below. It is dropped when the agent did something in between that the log tells, or when the person pressed Enter in the terminal after the click: they gave the agent its next prompt, and the hook of that prompt logs nothing while the stage is running. Before the click, a prompt that the person types ends the wait too. Not marked: a stage that waits for its CI check or for the approval of its push, since its agent is done; and a stage whose agent started again with the stage prompt. The parent of a subtask gets no line about it, since one restart can cut every subtask and only the owner resumes them.

**When Natamux types to an agent that runs.** One rule holds for every text and its Enter: `TerminalService::typing_hold`. It names the first reason that holds:

| Reason | How Natamux knows it | Ends |
|---|---|---|
| A menu of the agent: a permission or a question with options | Its hooks (`agents/hook_stages.rs`, `MenuShells`), whatever the state of the stage is | A later hook of the one who asked, a turn end, the next prompt, or Esc in the terminal |
| The menu of a plan limit (Claude Code) | `StopFailure` with the error `rate_limit`, or a limit message | The next hook of the main thread. An Enter there could pick a paid choice |
| Unsent text | The person's keys, and a prompt that Esc put back | Enter, Ctrl-C, Ctrl-U, or the next prompt |
| The person types | A key in the last 3 s | By itself |
| The agent loads | 10 s after its shell started, at most 30 s while it prints, and no hook yet | By itself |

What each path does then:

- **A stage prompt, the result of failed checks, Resume** (`stages/typing.rs`) wait and look again. After 60 s behind a menu or unsent text, the stage goes to `needs-input` (`agent.asked`, reason `prompt-not-sent`, the text in `unsentPrompt`), and the next **Resume** types that text. A stage that waits for the person or failed already refuses that event, but its text counts all the same. When Natamux stops while a text waits, the stage asks at once, so **Resume** types it after the restart. Only a crash loses it.
- **At the menu of a plan limit** these and the prompt of `natamux agent start` end the agent and start it again on its session with the text.
- **A click of a person** on **Resume** or **Send back** is refused with a 409 that says why, when the text could not go in: unsent text, and for a send back also a dialog. Drafts of review comments stay drafts.
- **Review comments** are refused at a dialog, unsent text, and while an agent that Natamux started still loads. A phone reply is the answer to a dialog, so it goes in there.
- **The typing queue** (notices, messages) holds its line, see 3.3 in `design-delegation.md`. The first prompt of an agent that takes none on its command line waits too.

An agent with no hooks tells of a menu only by its bell, which most often means a finished turn. So a bell holds back review comments, but no send back.

**Why it failed.** `StopFailure` carries `error`, a code such as `authentication_failed` or `server_error` ([hooks reference](https://code.claude.com/docs/en/hooks#stopfailure-input), checked 2026-12-22). The daemon puts it in words as the `reason` of `agent.failed`. `last_assistant_message` is not used.

**A failed stage goes on.** `StopFailure` fails the stage, but the Claude Code session lives on. Typing to the agent takes the stage up again (table above). **Start agent** on a failed agent stage logs `agent.resumed` for that stage and goes on as **Resume** does: an agent that still runs is asked to go on; with none left, the stage's agent starts again in its terminal, on the stage's last session.

**A stage at a plan limit resumes after the reset, by a click.** When the `agent.failed` of a stage has a `resetsAt` ahead (the agent's own usage data gave it), the stage card offers to resume it then. The click is `PUT /tasks/:id/resume` `{ stage, on: true }`, **Cancel** is the same with `on: false`, and each logs `stage.resume-set`. The log is the only store, so a plan outlasts a restart (`natamux-proto/src/events/resume_plan.rs`, `stages/resume_plans.rs`).

- Anything that happens to the stage after the failure ends the plan: a resume by hand, a send back, a skip, a new failure. So a plan runs once, and the next limit needs a new click.
- The daemon checks once a minute against the wall clock, and resumes from 2 minutes after the reset. Claude Code can go on by itself at the reset, when the person picked that in its menu; its hook then ends the plan. After a sleep of the computer the stage resumes late.
- One stage resumes per check, the lowest task id first, and only into a free slot of `agents.maxRunningAgents`. A key in the terminal in the last 3 seconds holds it, and so does unsent text for 10 minutes. A program in the foreground that is no agent, such as an editor, holds it until it ends (Windows names no such program).
- The agent that still runs ends, and starts again on its session with the text **Resume** sends, as at a click on **Resume** at that menu. With no agent left, a shell that holds unsent text ends too, so the launch line never runs that text.

**Another agent takes over.** The agent a person picks for a stage that stopped (failed, idle or needs input) is the one that starts. The `agent.resumed` event then names it (`{ stage, agent }`), because the start runs later, on a thread of its own. The agent that worked there ends first, so no two agents write in one worktree. That holds for an agent that is a shell script too: only a shell is in front then, so the processes of the terminal tell. The new one gets the stage prompt and one line about the work already there. When a person quit the agent that Natamux launched, started another one by hand there, and now picks the first one again, the one started by hand ends too, and the first one goes on with its session and that one line. The pick goes before the stage's own `agent`, and the stage's `args` are left out. A prompt given with the pick waits for the first idle of the new agent. A turn that a restart cut is the old agent's, so the new one gets the stage prompt, not the text above. The pick stands for this round: also for **Resume** and after a restart, until the stage starts anew. In a group it does not become the task's agent: the next stage in that terminal, and a new round of the same stage, end it and start the task's agent. A stage that only asked about the setup script starts for the first time with the pick, so its `stage.started` names it (`picked`). When that start waits for a free slot (`agents.maxRunningAgents`), the pick waits with it. A task with a model loses it when its agent changes. With no agent named (**Restart agent**, `natamux agent start <id>`), each stage goes on with the agent it has, also when the start waited for the setup script. An agent that is a shell script has only a shell in front. A start with no new pick ends it too and resumes the stage, so no launch line is ever typed into the script.

On a stage that is `ready` after a **Retry**, the agent that still runs gets the stage prompt. On a stage at work whose agent is gone, the agent starts again as after a failure. Another agent picked there also stands for the round: the `agent.launched` event names it with the stage.

A `testing` stage with a `command` has no agent. When the daemon starts and such a stage is `running` (and not waiting for CI), it goes back to `ready` (`agent.stopped`) and its command runs again in a new shell.

A `ready` stage that waited for its workspace, or for the tasks it depends on, waits again after the daemon starts and starts when they are there. A task made with no agent (New workspace without an agent) keeps `withoutAgent: true` in its file until a person starts an agent, so no agent starts in its shell after a restart either.

The agent goes on with the last session it reported in the stage's shell (the list of open shells below), with no new prompt: `claude --resume <session_id>`, `codex resume ... <id>` and so on. An agent without one (for example after you quit it with `/exit`) goes on with the `sessionId` that the hooks of that stage logged. With no id yet (the agent was in its first turn), the start of the daemon uses `claude --continue`, the newest session of the worktree, for a stage outside a group. A stage of a group, and **Resume**, start the agent with the stage prompt instead, since the stages of a group share the folder. Other agents with no session start with the stage prompt. An `agent.resumed` from a hook never starts an agent, since it comes from one that runs.

**The other shells after a restart.** The daemon keeps the open shells of each task in `<dataDir>/tasks/<id>.open-shells.json`: `[{ name, agent, session }]`. It writes the file when a shell starts, when an agent is launched in a shell, when a hook from a Natamux shell (`X-Natamux-Terminal`) names a new session, and when an agent typed by hand shows in a shell's processes (with no session), never on a hook that changes nothing. A shell that closes, and an agent that leaves the foreground of its shell, are written down only when they stay so for 3 s, so the file is the same after a quit, a kill or a crash: agents and shells that end with the app come back, the ones the person quit or closed do not. An agent that could not come back keeps its entry, so the next start tries again. At shutdown the daemon stops writing. The file goes when the task is done, cancelled or deleted, or its workspace is removed.

At the next start, before the daemon listens, every listed shell of an unfinished task with a workspace waits, except the shells of the stages above (their agents start as described; a shell whose stage agent did not start waits too). `GET /tasks/<id>/terminals` lists waiting shells in `terminals` and in `restoring` (`{ "<shell>": "<agent>" | null }`); the sidebar shows a waiting agent as an agent row. The first WebSocket attach without `shellId` to any shell of the task opens the task: every waiting agent of it starts, the attached shell's first, and goes on with its session with no prompt. An agent with no session goes on with the newest session of the folder (`--continue`, `codex resume --last`, `gemini --resume`); a second one of the same kind in the task comes back plain, since both would open that session. A plain shell starts with its own attach. A start that fails (the task waits for other tasks, too many shells) leaves the attached shell plain and lets the others wait again. A restored launch logs `agent.launched` with `terminal` and `restored: true` and does not change the task's agent. A shell started by a stage or a person under a waiting name replaces it as a plain shell. A restored agent, and an agent that the start of the daemon relaunches, stay in `restoring` until a program that is not a shell is in the foreground, at most 15 s; the dashboard shows a spinner chip meanwhile. The daemon saves the screen of each open shell (`snapshot_tail` of `CATCH_UP_HISTORY_ROWS`) to `tasks/<id>.screens/<shell>.ans` when the task's shells go quiet, at most every 5 s while they print, and at shutdown; the files of shells that leave the open-shells list go with them. The first start of a listed shell in a daemon's life writes that screen into the new screen model, then a reset of modes and a dim "Restored after restart" line, so the first snapshot already shows it. `reserved` lists the shells the task's stages may use: each stage's terminal at its next start, its pinned terminal, and the stage command's terminal. The app's New terminal and a stage command never take one of these names, so a stage never types into a shell a person opened.

| Agent | Resume command |
|---|---|
| Claude Code | `claude --resume <id>` |
| Codex | `codex resume <hook and trust flags> <id>` |
| Gemini CLI | `gemini --resume <id>` |
| GitHub Copilot | `copilot --resume <id>` |
| Cursor | `cursor-agent --resume <chatId>`; the hooks' `conversation_id` is the chat id |

**Pause an idle agent.** `IdlePause` (`agents/idle_pause.rs`) keeps the last hook signal of each Natamux shell in memory, with its time. Once a minute it pauses shell T of task X when all hold: the project's `agents.pauseIdleAfterMinutes` is N > 0 (default 30); T's last signal is `TurnEnded`, N or more minutes ago, and `backgroundSince` is unset; X is not done or cancelled; an agent runs in T, Natamux knows which, and it has a session; and no client of T is visible. After a daemon restart nothing is known until the next turn end; an agent restored with no prompt counts as a turn end at its launch, so it can pause again.

The pause, in this order: `OpenShells::pause` puts T in `waiting` and writes `paused: true` for it in the open-shells file (`[{ name, agent, session, paused }]`); `TerminalService::pause_one` ends T as `close_one` does, but each client gets `{ "type": "paused", "minutes": N }` instead of `exit`; `StageRun` forgets what it knew of T; and the daemon logs `agent.paused` (source `system`, payload `{ terminal, agent, session, idleMinutes }`). A short `pausing` set keeps a `sync` in between from taking T for a replaced shell.

A paused agent starts again on its session: with no prompt on a visible attach, or an attach to T itself (a hidden attach to another shell of X leaves it paused); with the prompt on a stage launch in T, on a review comment (`POST /tasks/<id>/agent/message`) or on a start with a prompt (`POST /tasks/<id>/agent`). After a daemon restart a paused shell waits, and the start of the daemon does not relaunch it. The mark goes once T is open again, or when T is forgotten. `NATAMUX_IDLE_MINUTE_MS` sets the length of one minute, for the E2E images only.

**Resume while the agent still runs.** The agent waits at its prompt, so a click on **Resume** types `Go on with the stage you are working on.` to it, but only when the last thing it did in that stage was to end its turn (`Stop`). A turn that a restart cut gets its own text (above). Only the agent's own events count: a start of the agent after a restart, a CI result or an edit of the task in between do not. An agent that asked (`PermissionRequest`) gets nothing, since the Enter would answer its menu. A double click types the prompt once: the second `agent.resumed` is not accepted.

**Background work.** A `Stop` is "with background work" when `background_tasks` has an entry whose `status` is not `completed`, `failed`, `killed` or `stopped`, or (with such a task) `session_crons` has an entry; scheduled prompts alone end the turn (see T-0390 below). The agent then only paused: the work wakes it again, for example when `pnpm test` in a background shell ends. So the task stays running, the `agent.waiting` event lists the work (at most 5 entries of 200 characters, in `payload.waitingFor`), and the task's one-line summary says "Waiting for Bash: pnpm test and 1 more". The task keeps `backgroundSince` until the agent shows up again or the task leaves running; until then it is never "quiet". Entries that cannot be read are skipped, so a `Stop` with only bad entries ends the turn as before. The `Stop` after `natamux done` is dropped as always, with or without background work.

**Background work since T-0390.** #116 kept every turn end with background work quiet. Four cases hid things, so:

- A question wins. A `Stop` whose last message is a question gives `agent.asked` (with `waitingFor`), even with work left: the task needs input and rings. Turns that the work starts later do not answer it; only the user's prompt does. A new question in such a turn logs `agent.asked` again (not accepted: the state stays needs input, as with a second `natamux ask`). `wait_reason` takes the newest `agent.asked` of the current wait, accepted or not, so the sidebar row and the details show the newest question.
- Scheduled prompts alone do not hold the turn. With no running task left, a `Stop` with `session_crons` ends the turn: `agent.finished` with `payload.scheduled` (the prompts, else their schedule), and the event's detail in the activity list says "Finished its turn · next: <first scheduled prompt>". The cron is kept. The hook service reports such a turn end as paused to the idle pause, so it never ends the shell and the cron with it. After a daemon restart the agent is relaunched and its session crons are gone.
- A turn that background work started, not the user, is a "background turn". `UserPromptSubmit` reads `prompt`: one that starts with `<task-notification>` is a wake by background work; one that equals a scheduled prompt of the last turn end is a cron firing (the daemon compares the first 200 characters and drops them before it logs anything). Any other prompt is the user's. The hook service keeps, per shell and in memory only, whether the user sent a prompt since the last turn end. A turn end that leaves work again (`agent.waiting`, or `agent.finished` with `scheduled`) after a background turn gets `payload.backgroundResult: true`, and the task gets `backgroundResultAt`. The app shows the task as unread until it is opened, and rings only with "Notify when a background result arrives" on. After a daemon restart no turn is marked until the next turn end.
- Hung work. With "Flag background work older than" set (`flagBackgroundAfterMinutes` in `view.json`), a running task that waits for background work turns quiet once it has had no update for that long, and is listed in Needs you. Its sidebar row says "Waiting for <first entry> since <HH:MM>" (the entry from the agent's line, the time of the last update; a blurred project shows "background work" instead of the entry); the details banner says "Background work with no sign of life for 2h. It may hang." Off by default. The app passes the setting with the clock to every quiet check (`Attention`).

## Which task a hook belongs to

1. The `X-Natamux-Task` header, when it holds a task id that exists. The header gets its value from the `NATAMUX_TASK_ID` environment variable of the Claude Code process.
2. Otherwise the task whose workspace contains the hook's `cwd`. This works for a session that was started by hand inside a workspace.
3. Otherwise the hook is ignored.

The daemon always answers `200 {}`, so a hook that matches nothing never shows as an error in Claude Code. Without the token it answers 401.

## Turning it on

In a Natamux task terminal, plain `claude` is enough: the worktree's `.claude/settings.local.json` has the `command` hooks. Adding `--settings "$(natamux hooks claude-code)"` there runs both sets, and each event reaches the daemon twice. Use the flag only where Natamux did not prepare the folder, or where that file is the user's own:

```sh
# in a terminal that can reach the daemon
export NATAMUX_TOKEN=<token the daemon printed>
export NATAMUX_TASK_ID=T-0001        # optional when claude starts inside the task's workspace
claude --settings "$(natamux hooks claude-code)"
```

`natamux hooks claude-code` prints the settings JSON: one `http` hook for each event above, pointing at `$NATAMUX_URL` (default `http://127.0.0.1:4317`). `Interrupt` is in it only when the `claude` on the PATH knows it (see "Esc" below). The token and the task id are never written into it.

## Start from the dashboard

**Start Claude Code** in the details of a task makes the workspace when there is none, then types this into the task's terminal:

```sh
claude '<title> - <description>'
```

- The hooks are in the worktree's `.claude/settings.local.json` (see `agent-adapters.md`, agents started by hand). Each runs `natamux hook claude-code`.
- When that file has hooks of the user's own, Natamux leaves it alone and adds `--settings '<data dir>/claude-code-settings.json'`. The daemon writes that file at start, and beside it `claude-code-settings-interrupt.json`, the one it gives to a Claude Code that knows the `Interrupt` hook. Each holds the `http` hooks of `natamux hooks claude-code`, pointed at the daemon on loopback, so nothing has to be installed in `~/.claude`. Natamux never passes both: Claude Code would run each hook twice.
- Why commands in the worktree and not `http` hooks: GitHub Copilot CLI (1.0.12 and later) reads `.claude/settings.json` and `.claude/settings.local.json` too. It refuses an `http` hook that is not `https://` and prints a warning at start. `natamux hook claude-code` does nothing without `CLAUDECODE=1`, which Claude Code sets and Copilot does not, so Copilot's events never reach the daemon as Claude Code's.
- The shell of the terminal has `NATAMUX_TOKEN`, `NATAMUX_URL` and `NATAMUX_TASK_ID`, so the hooks name the task.
- `NATAMUX_CLAUDE_COMMAND` replaces `claude`, for example with a full path.
- The task gets `agent: claude-code` and an `agent.launched` line in its activity. The first prompt then moves it to running through `UserPromptSubmit`.
- The prompt is put on one line: the shell runs the command at the first line end.

## Esc

`Stop` does not fire when the user interrupts Claude Code (Esc). Claude Code 2.1.335 and later run the `Interrupt` hook instead, and the turn ends as after a `Stop`: the task is `idle`.

- **Only for a version that knows it.** The changelog of 2.1.332 says that 2.1.331 and older open a dialog at start for a settings file that names an unknown hook event. That would hold a launch. So Natamux writes `Interrupt` only for a program that answers `claude --version` with 2.1.335 or later (`natamux-agents/src/claude_version.rs`). It asks at each new shell and at each start of Claude Code, and runs the program again only when its file changed, since Claude Code updates itself.
- **The worktree's file serves every Claude Code there.** Each new shell writes `.claude/settings.local.json`, and so does each start. So it names `Interrupt` only when all of these know it: the `claude` on the login PATH, the program of `NATAMUX_CLAUDE_COMMAND`, and the program of each custom agent based on Claude Code. One old program takes the hook out of the file for all of them. The file for `--settings` goes by the program that starts.
- **What counts as old:** a program that is not installed (a bare name is looked up on the login PATH, so a shell alias does not count), gives no answer within 3 seconds, or has another name than `claude`, such as a wrapper. The hooks are then the ones from before. So a wrapper set as `NATAMUX_CLAUDE_COMMAND` or as a custom agent keeps the hook out of every worktree's file.
- **The stopped prompt can come back.** When Esc comes before any answer, Claude Code puts the prompt back into its input box, says its changelog. No hook and no key tells that. So after an `Interrupt` with no tool call and no permission since the prompt, Natamux takes the box as holding unsent text: it types nothing there until a person sends a prompt or empties the box with Enter, Ctrl-C or Ctrl-U (`TerminalService::note_text_back`). An answer of text only has no hook, so an Esc after one counts as before any answer. After a tool or a permission the box is empty.
- **The shell stays.** The hook names no background work, so the idle pause does not end the shell of a turn that ended with it. Codex's `Interrupt` lets the shell pause.

**Known gap.** With an older Claude Code, or one that counts as old, a task that was running stays "running" after Esc until the next hook arrives. Other ADEs have the same problem (Orca guesses an interrupt for this). Seen in the first real session below: the last event of the test was an `agent.resumed` with no `agent.finished` after it.

What Natamux does about it: every hook of a running task, even one that changes nothing (for example `PostToolUse`), moves the time of the task's last update, at most once every 30 seconds. It adds no line to the task's log, so the dashboard does not read the log again for it. When a running task has had no update for 10 minutes, and its agent does not wait for background work, the dashboard marks it "quiet", lists it among the tasks that need you, and says it may be stuck, interrupted or closed. It is a hint, not a state: the task stays running until you or the agent change it. The 10 minutes are a guess: a long command keeps an agent silent without any hook, so such a task can be marked quiet by mistake.

## Verified with a real session

2026-10-08, Claude Code on a Mac, the daemon in a GitHub codespace, the port forwarded with `gh codespace ports forward 4317:4317`, hooks from `natamux hooks claude-code`.

- `UserPromptSubmit` on a draft task wrote `task.readied` and `agent.started`, 24 ms apart. The task went from draft to running.
- Before stages existed, `Stop` wrote `agent.finished` and the task went to in review (it goes to needs input now). A prompt typed while in review wrote `agent.resumed`. Three such rounds all matched. Every event had the source `agent` and was accepted.
- An interrupted prompt left the task running (the known gap above; this version had no `Interrupt` hook).
- **A proxy can block the hooks.** With a proxy set on the machine, both hooks failed with "proxy refused the connection". Claude Code sends an `http` hook through the proxy, and the docs do not say that loopback is exempt for hooks. `export NO_PROXY="localhost,127.0.0.1"` and `export no_proxy="$NO_PROXY"` before starting `claude` fixed it. Many company machines have a proxy, so a user may need this. A `command` hook that runs `curl --noproxy "*"` is the other way round it. Natamux now adds `127.0.0.1,localhost,::1` to `NO_PROXY` and `no_proxy` in every task terminal and keeps the hosts already there (`no-proxy.ts`). A shell profile that sets these variables again must keep `127.0.0.1` in them.
- **`--settings` adds to the other hooks, it does not replace them.** Claude Code reported "Ran 2 stop hooks" although these settings define one. The second came from the user's own settings. This is evidence from one session, not a statement in the docs.

## `Interrupt`, recorded from real sessions

2026-12-23, Claude Code 2.1.356 on a Mac, in a terminal with a logging `command` hook on each event of `CLAUDE_CODE_HOOK_EVENTS`. The hooks did not go to a daemon.

| Esc | Hooks before | `Interrupt` | Hooks in the 8 seconds after |
|---|---|---|---|
| Right after the prompt | `UserPromptSubmit` | after 0.12 s, `reason: stop` | none |
| While a Bash command ran | `UserPromptSubmit`, `PreToolUse` | after 0.14 s, `reason: stop` | none: no `PostToolUse`, `PostToolUseFailure` or `Stop` |
| At a permission prompt | `UserPromptSubmit`, `PreToolUse`, `PermissionRequest` | after 0.11 s, `reason: permission_denied` | none |

Each had `source: user` and `via: terminal`, and no `background_tasks`. The test `a_recorded_interrupt_ends_the_turn` keeps the payload.

## Seen in a session transcript (T-0390)

Checked on 2026-11-26 in the transcript of a Claude Code 2.1.322 session of 2026-11-10 (a Natamux task terminal, hooks on). A real session was not run for this task: the owner's Mac runs no extra agent sessions for checks.

- A background shell that ends while the agent is idle wakes it with a user turn. The prompt is the notification itself, and `UserPromptSubmit` fires for it (its hook context was attached 132 ms later):

  ```
  <task-notification>
  <task-id>brq24mb42</task-id>
  <tool-use-id>toolu_…</tool-use-id>
  <output-file>…/tasks/brq24mb42.output</output-file>
  <status>completed</status>
  <summary>Background command "Start Docker site for …" completed (exit code 0)</summary>
  </task-notification>
  ```

  So a background turn is told by its prompt (`wake: background`), not by a missing prompt. The test `marks_a_prompt_that_background_work_sent` keeps this shape.
- A finished background agent comes back the same way (seen in this task's own session: a queued `<task-notification>` with `<status>completed</status>`).

## Not verified

- The permission path (`PermissionRequest`, and `Notification` with `permission_prompt`). In the test, Claude Code did not ask for permission to create a file, so those hooks never fired. The tester's guess is that the session ran in an auto permission mode (not checked). Skipped on purpose; it is covered only by tests with made-up input.
- That the `id` in `background_tasks` is the `agent_id` of the subagent. The `<task-id>` of the prompt that wakes the main thread was seen to be it (2026-12-23). If the list had other ids, a `Stop` would end the wait of a subagent too early, as before.
- How fast a permission prompt moves the task to "needs input".
- `Interrupt` with background work still running, and with the reasons `rewind` and `other`.
- The prompt that comes back into the input box after Esc, with a real session.
- The dialog of 2.1.331 and older for an unknown event: from the changelog only.
- How Claude Code behaves when the daemon answers slowly. The hooks use a 5 second timeout.
- `Stop` with background work. Built from the docs only. Still to check with a real session: the `status` values of `background_tasks`, which hook comes first when a background shell ends, and whether a scheduled wakeup shows in `session_crons`.
- The prompt of a cron that fires (T-0390). Natamux takes it to be the cron's `prompt`; when it is not, the turn counts as the user's and is not marked. When a wake sends no `UserPromptSubmit` at all, the "no prompt since the last turn end" rule still marks the turn.
- `SubagentStop` of a subagent whose permission was denied, or that was stopped by hand. From the hook schema text of Claude Code 2.1.356 only. Without it, the wait ends with the next `Stop` or prompt.
- Every other hook event (`TaskCompleted`, `WorktreeCreate` and more). They could give finer states later.
- A session that Claude Desktop or the VS Code extension runs: the docs say `permission_prompt` is timed differently there.
- Finding the task by the working directory (no `NATAMUX_TASK_ID`). The session in the test ran outside the workspace, so only the header path was tried.
