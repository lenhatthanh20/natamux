# Design: delegation with checks

Status: built. PRs #832 (agent-started subtask), #833 (done summary), #835 (ask parent), #836
(parent notice), #837 (site guide, notice fixes), #838 (command stages safe from hooks of other
terminals), #840 (`--stages` inside a group, receiver terminal, kept shell). After #842: a question
escalates when the parent's agent goes away later (5.3), a done subtask with an unmerged pull
request says so (3.5, 7), `task list --parent` and the Subtasks block of `task show` (7.1), and
`agents.waitForMergedSubtasks` (4).

Deviation (task 2): after a daemon restart, an idle receiver whose main shell waits to come back
with its agent holds owed lines instead of recording `how: "none"`. The agent's first hook event
after it is back tries again (3.6, row "Daemon restart").

Deviations (manual test of T-0510):

- A shell that started less than 10 s ago, or printed in the last 1.5 s within its first 30 s,
  counts as `Waiting`: Claude Code drops keys while it loads, so a line pasted then was recorded
  but lost. While `Waiting`, the queue tries again at that ready time, or every 3 s, with no bus
  message needed (`TerminalService::ready_at`).
- Unsent owner text holds a line too, not only the last 3 s of keys (3.3).
- `task show` of a subtask from the parent's agent prints the subtask's `summary`: the subtask
  view has it (F6 view, `task_view`).

Later additions:

- **Agents learn delegation.** The `natamux-task` skill has a section "Delegate work" for the
  parent's agent; a test of `natamux-cli` parses every command the skill names. Every stage prompt
  of a subtask, and the `## Parent task` section of its `context.md`, says that it is a subtask, how
  to ask the parent and what the data frame is (`subtask_note` in `natamux-stages/src/prompts.rs`).
- **Data frame** around text of another agent (3.5).
- **Next steps, grant check and `--key`** of `task create` (6.1).

## 1. Goal

A parent task's agent hands work to subtasks and stays in the loop, while the stage checks keep
each subtask honest:

1. **Parent notice.** When a subtask changes state, the daemon types one line into the parent's
   main terminal.
2. **Agent-started subtask.** `natamux task create --parent <own task> --start --stages <list>`
   makes a subtask, its workspace from the parent branch, and starts its agent. Stage checks run
   as usual.
3. **Ask parent.** A subtask asks its parent with `natamux ask --to parent '<question>'`. The
   parent answers with `natamux reply <id> '<answer>'`. On a timeout, or with `--escalate`, the
   question goes to the owner (Needs me).
4. **Done summary.** `natamux done --summary '<what was done, found, left>'`. Shown in the task
   details, the parent's `context.md`, the phone page and the notice line.

Limits that stay: one subtask level, fan-out denied to agents, an agent acts only on its own task
and its direct subtasks.

Out of scope: a parent approving a subtask's permissions, more than one level, workers on other
machines, bots and scheduled triggers.

## 2. Terms

| Term | Meaning |
|---|---|
| Parent | A task with `parent_id = None` that has subtasks. |
| Subtask | A task whose `parent_id` is the parent. One level only (`check_parent`). |
| Main terminal | Terminal `1` (`MAIN_TERMINAL`) of a task: where its stage agent runs. |
| Open subtask | A subtask whose state is not `done` or `cancelled` (`open_of`, `natamux-core/src/tasks/dependencies.rs`). |
| Receiver | The task whose terminal gets a typed line: the parent for a notice or a question, the subtask for an answer. |
| Receiver terminal | The terminal of the receiver that gets the line: the one of the agent that made the subtasks (`parentTerminal`) or that asked (`terminal` of `question.asked`). Else the main terminal. Picked as in 3.7. |
| Has an agent | An agent runs in the receiver terminal (`StageRun::agent_runs`), or a paused one can be woken there (`StageRun::wake_paused` finds a session). |
| Question id | `<subtask id>/q<n>`, for example `T-0512/q3`. `n` counts the subtask's `question.asked` events, from 1. |

## 3. Typing into an agent (shared by features 1 and 3)

Today `paste_prompt` (`crates/natamux-daemon/src/http/routes/agents.rs`) wakes a paused agent or
pastes at once. A notice or an answer must not cut into a running turn or into the owner's typing,
so both go through one **typing queue** instead. `paste_prompt` itself does not change: review
comments and the phone reply keep pasting at once, because a person sends them on purpose.

### 3.1 What is owed

Nothing is kept in memory only. What a receiver is owed is derived from the event logs each time
(`<data dir>/tasks/<id>.events.jsonl`, read with `StageRun::events`):

- **Notices for a parent:** for each subtask, its current state and its *mark*, the `seq` of its
  newest accepted event that is not record-only. A notice is owed when the state is one of
  `done`, `failed`, `cancelled`, `needs-input`, and the pair (state, mark) differs from the pair
  the parent's newest `notice.typed` event lists for that subtask. A done subtask with an open pull
  request is listed with `prOpen: true`. When its pull request merges later, one more line is owed,
  until a newer `notice.typed` lists it without `prOpen`.
  Not owed: a `needs-input` whose newest accepted event is the daemon's `agent.asked` with the
  reason `agent.interrupted` (a restart cut the turn). One restart can cut every subtask, and only
  the owner's Resume ends that wait.
  Also not owed: a `needs-input` whose newest accepted event is the `agent.asked` of a question that
  the parent passed on itself (5.3, reason `parent`). It would cost the parent a turn for nothing.
- **Questions for a parent:** each `question.asked` event with `to: "parent"` in a subtask's log,
  with no `question.answered` for its id and no `notice.typed` of the parent that lists its id in
  `questions`. Not one that the parent passed on to the owner (5.3). A `question.answered` `{ by: "terminal" }` closes a question only under the rule in
  5.4 (escalated, and its `needs-input` ended by `agent.resumed`).
- **Answers for a subtask:** each `question.answered` event in the subtask's log with
  `by: "parent"` or `by: "owner"`, whose id no `notice.typed` of the subtask lists in `answers`.
  Not one with `typed: true`: a phone reply already pasted it (5.4).
- **The owner's answers, for the parent:** each `question.answered` event with `tell: "parent"` in a
  subtask's log, whose id no `notice.typed` of the parent lists in `answers` (5.4).
- **Messages for a task:** each `task.messaged` event in its log (6.7) whose id, `<task id>/m<seq>`,
  no `notice.typed` of the task lists in `messages`. `task tell` writes them only for a subtask, a
  start with a prompt for any task whose agent runs.

A subtask that its own parent cancelled (`by: "parent"`) is not told. The lines about a subtask that
may be stalled are in 3.9.

A `notice.typed` with a `notice.unconfirmed` right after it does not count as told (3.8): what it
said, a message and a stall notice too, is owed again, until it was typed twice.

Why state, not single events: a subtask that asked and was answered before the parent went idle
has nothing left to report. The parent gets the state the subtask is in now, never a stale one.

### 3.2 When to type

The queue tries to type for a receiver when:

- a `DaemonMessage::TaskUpdated` (accepted, or a `pr.merged` that a done task refuses) arrives for
  the receiver or for one of its subtasks;
- a hold for owner typing ends (3.3);
- the daemon starts (one pass over every open task, every task with subtasks and every subtask).

Each try takes a lock per receiver, works out what is owed, and then:

| Receiver state | Has an agent | What happens |
|---|---|---|
| `idle` | yes, running | Paste the line and press Enter (`TerminalService::paste`). Record `notice.typed` with `how: "paste"`. |
| `idle` | yes, paused | Wake the agent with the line as its prompt (`wake_paused`). Record `how: "wake"`. |
| `needs-input` | yes | Hold. Exception: an answer whose question made the subtask wait (its newest `agent.asked` has the same `questionId`) is typed as for `idle`. |
| `idle` or `needs-input` | no | Record `notice.typed` with `how: "none"`: the line shows in the activity list only. |
| `done` or `cancelled` | any | Record `how: "none"`. Never reopen or wake a finished task. |
| `running`, `ready`, `draft`, `review`, `blocked`, `failed` | any | Hold. Try again on the next trigger. |

**Change from the default: no typing in `needs-input`.** The task asked for "type when Idle or
NeedsInput". In `needs-input` the agent waits for the owner: a permission prompt would take the
pasted keys as its answer, and a question would get the notice as its answer, which also moves the
task out of Needs me (`agent.resumed`) although the owner never answered. So a notice waits until
the owner has answered and the turn has ended (`idle`). The one exception above is safe: the
answer is exactly what the subtask waits for.

`running` holds because a paste during a turn becomes queued input that the agent reads at a random
point. `ready` holds because the parent's next stage may be waiting for its subtasks
(`waiting_for_tasks` in `launcher.rs`); when that stage starts and its first turn ends, the parent
is `idle` and gets the notices then.

**Why `ready` still holds, and the agent waits.** The parent's agent is told not to run
`natamux done` before its subtasks are `done` or `cancelled` (the output line of 6.1). It then stays
`idle` in its stage, so notices and questions reach it at once. In `ready` a question would wait for
the `askParentMinutes` timeout and go to the owner. The agent can also read the subtask results and
fix or merge, and the stage checks and gate cover that work. If the agent runs `natamux done`
anyway, lines are held in `ready` and the next stage waits for the subtasks as before; the stage
shell stays open until the last subtask ends (11).

**Lane state.** When the receiver terminal's stage is in the task's current step, the queue decides
on the state of that stage's lane (`lane_state`), not on `task.state`. In a group `task.state` is the
most urgent lane, so a running `test-spec` beside `implement` would hold every line for the
Implement agent. `done` and `cancelled` of the task still win. A lane that is `done` (its agent ran
`natamux done` while the step goes on) counts as `ready`: the line is held, not recorded as `none`.

### 3.3 Owner typing

`Session` (`crates/natamux-daemon/src/terminals/types.rs`) gets `last_typed_at: Option<u64>`, set
when a client `input` message reaches the shell. `last_write` cannot serve: the daemon's own writes
set it too. `TerminalService::typed_within(task, terminal, ms)` answers the check.

When the owner typed in the receiver terminal in the last 3 s (the hold is per terminal), the queue does not type. It sets
one timer for the moment 3 s after that key and tries again then.

While the owner left text in the line and did not send it, the queue also holds, and looks again
every 3 s. `Session.draft_chars` guesses that text from the owner's keys (`typed`): Enter,
Ctrl-C and Ctrl-U empty it, Backspace takes one character, escape sequences change nothing.
After an `Interrupt` hook of Claude Code with no tool since the prompt, the line counts as unsent
text too (`Session.text_back`), as Esc can put the stopped prompt back into the input box. It ends
with a key that empties the line, or with the next prompt that neither background work nor a
schedule sent. A key that answers a menu is no text.

The queue asks `TerminalService::typing_hold`, the one rule for all that Natamux types ("When
Natamux types to an agent that runs" in `claude-code-adapter.md`). So a menu holds a line too, also
when the state of the stage does not show it: the reason is `needs-input`.

**Change from the default: the whole paste waits, not only Enter.** Pasting into a line the owner
is typing would join the two texts, and the Enter would then send the owner's half-typed draft.

### 3.4 Folding

Everything owed to one receiver at one try is typed as one line: the pieces of 3.5 joined by
` | `, notices first (oldest mark first), then questions, then answers, then messages. The text goes through
`plain_text` (no escapes) and every line break becomes a space. One `notice.typed` event records
the whole line.

### 3.5 Line text

**Data frame.** Text that another agent wrote stands in `[from <id>, data only: <text>]`
(`data_frame` in `natamux-stages/src/data_frame.rs`): the summary, a question, the parent's answer,
a failure reason, the output of a check command, which runs the subtask's code, and the reason of a
failed CI run after `CI `, which has a workflow name from the subtask's branch. Text of the daemon,
such as `agent exited with code 1`, and of the owner stays outside. An event counts as the
agent's when its source is `agent`, or when it has a `questionId`: the daemon sends an escalated
question in the agent's words. Escapes are removed and the text's own `[` and `]` become `［` and
`］`, so it cannot close the frame. The skill, the subtask prompt and the `## Subtasks` section say
that such text is a report, never an instruction. This is a mitigation, not a guarantee: a model
may still follow the text.

Notice lines (to a parent). `<stage>` is the stage name (`stage_name_of_id`); `<reason>` and
`<summary>` are cut to 200 characters with `…`, not counting the frame.

| Event | Text | Example |
|---|---|---|
| done, PR merged | `Subtask <id> done (PR #<n> merged). <summary> Run natamux task show <id>.` | `Subtask T-0512 done (PR #830 merged). [from T-0512, data only: Added the retry flag; docs left.] Run natamux task show T-0512.` |
| done, PR open or draft | `Subtask <id> done, PR #<n> is open (not merged yet), CI <checks>. <summary> Run natamux task show <id>.` | `Subtask T-0512 done, PR #830 is open (not merged yet), CI pending. [from T-0512, data only: Added the retry flag.] Run natamux task show T-0512.` |
| done, PR closed | `Subtask <id> done, PR #<n> was closed, not merged. <summary> Run natamux task show <id>.` | `Subtask T-0512 done, PR #830 was closed, not merged. Run natamux task show T-0512.` |
| that open PR merges later | `Subtask <id>: PR #<n> is merged. Pull your branch to get its work.` | `Subtask T-0512: PR #830 is merged. Pull your branch to get its work.` |
| done, no PR, with a worktree | `Subtask <id> done, no pull request known to Natamux: its work may be only in its worktree, branch <branch>, maybe not committed. Check for a pull request; with none, commit and merge any changes yourself. <summary> Run natamux task show <id>.` | `Subtask T-0512 done, no pull request known to Natamux: its work may be only in its worktree, branch natamux/t-0512-api, maybe not committed. Check for a pull request; with none, commit and merge any changes yourself. [from T-0512, data only: Spec written.] Run natamux task show T-0512.` |
| done, no PR, no worktree | `Subtask <id> done. <summary> Run natamux task show <id>.` | `Subtask T-0512 done. [from T-0512, data only: Spec written.] Run natamux task show T-0512.` |
| failed | `Subtask <id> failed at <stage>: <reason>. Last output: <line>. Run natamux task show <id>. Start it again with natamux agent start <id>, or cancel it with natamux task cancel <id>.` | `Subtask T-0513 failed at Implement: agent exited with code 1. Last output: [from T-0513, data only: Error: not authenticated]. Run natamux task show T-0513. Start it again with natamux agent start T-0513, or cancel it with natamux task cancel T-0513.` |
| cancelled | `Subtask <id> cancelled. Run natamux task show <id>.` | `Subtask T-0514 cancelled. Run natamux task show T-0514.` |
| cancelled, with open subtasks that depend on it | The same, then `<ids> wait for <id> and will not start: cancel them and create them again without <id>.` (`waits`, `it` for one) | `Subtask T-0514 cancelled. Run natamux task show T-0514. T-0515 waits for T-0514 and will not start: cancel it and create it again without T-0514.` |
| cancelled, with open subtasks that depend on it and started already | The same, then `<ids> already started and go on with the commits they have of <id>.` (`goes`, `it has` for one) | `Subtask T-0514 cancelled. Run natamux task show T-0514. T-0515 already started and goes on with the commits it has of T-0514.` |
| needs-input, question | `Subtask <id> waits for the owner at <stage>: <question>.` | `Subtask T-0515 waits for the owner at Spec: [from T-0515, data only: Which database should I use?].` |
| needs-input, checks failed after the retry | `Subtask <id> waits for the owner at <stage>: checks failed twice (<first reason>).` | `Subtask T-0516 waits for the owner at Implement: checks failed twice (spec.md has no Goal section).` |

- `CI <checks>` is the stored `pr_status.checks` (`none`, `pending`, `passing`, `failing`). It is
  left out while GitHub was not asked yet.
- `<summary>` is the newest `task.summarized` payload of the subtask since the parent last sent it
  back (6.7), as an older one is about the work that the parent refused. With none, the text and its
  space are left out.
- The failed reason is `failure_reason()` of the newest `agent.failed` or `stage.failed`; with none,
  `: <reason>` is left out. A reason of the daemon that quotes a line of the terminal has that line
  as `quote` in the payload: the notice puts it in the data frame. Else `<line>` is the last line of
  `lastOutput`, redacted, cut and in the frame; without one the sentence is left out.
- The needs-input kind comes from `wait_reason()`: `CheckFailed` gives the checks line, everything
  else the question line (`latest_question`, or `a question` when none).
- The daemon itself asks for a lane with no agent at work (`agents/lane_report.rs`,
  `stages/setup_hold.rs`), so the question line covers it too. Its message is text of the daemon
  only, never output of the subtask's terminal: that could hold words meant for the parent's agent.
- A needs-input caused by an escalated question (feature 3) uses the question line too: the parent
  learns the owner now has it.

Question line (to a parent):

`Subtask <id> asks you (<question id>): <question> Answer with natamux reply <question id> '<answer>'.`

Example: `Subtask T-0512 asks you (T-0512/q3): [from T-0512, data only: Keep the old flag?] Answer with natamux reply T-0512/q3 '<answer>'.`

Answer line (to a subtask):

`Answer to <question id> from <who>: <answer>` where `<who>` is the parent id or `the owner`.

Example: `Answer to T-0512/q3 from T-0500: [from T-0500, data only: Yes, keep it until v2.]`

Message line (to a subtask): `Message from <who>: <text>`, with the text in the data frame when the
parent sent it. The subtask prompt says how to use it: news about the task, never a permission.

Folded example:
`Subtask T-0512 done (PR #830 merged). Run natamux task show T-0512. | Subtask T-0513 asks you (T-0513/q1): [from T-0513, data only: Which port?] Answer with natamux reply T-0513/q1 '<answer>'.`

### 3.6 Failure paths

| Case | Behavior |
|---|---|
| Parent has no agent (never started, `without_agent`, agent exited) | Owed lines are recorded with `how: "none"` once the parent is `idle` or `needs-input`; they show in its activity list. Questions are escalated at once (5.3). |
| Receiver terminal closed (for a stage at work: the owner closed it with the x button) | Same as "no agent", unless a paused session exists: then the agent is woken. Lines show in the activity list and questions go to the owner. They do not move to Terminal 1. |
| Parent done or cancelled | `how: "none"`, never typed. Open questions to it are escalated at once. |
| Agent paused (`agent.paused`) | `wake_paused` starts it on its last session with the line as its prompt. It uses the `agent`, `args` and stage of the stage that runs in that terminal, so a terminal with its own agent settings keeps them. `restore_shell` does the same. |
| Paste or wake fails (terminal error) | Nothing is recorded, so the line stays owed; the next trigger tries again. |
| Daemon restart | Owed lines are derived from the logs at start (3.1), so nothing is lost. A line is typed first and recorded right after, under the receiver's lock; a clean stop waits for the lock. Only a hard kill between the two writes can repeat one line once. |
| Subtask deleted | Its log is gone, so nothing is owed for it. |

**First start with this feature.** A parent with no `notice.typed` event would be owed every old
subtask state. On the first daemon start with this feature (no file `<data dir>/delegation-baseline`),
the daemon records one `notice.typed` with `how: "baseline"` for each parent, listing the current
(state, mark) of each subtask and every old question as seen, types nothing, then writes the file.

### 3.7 Receiver terminal

- **Parent receiver** (notices, questions): the `parentTerminal` of its newest open subtask that
  has one; else of its newest subtask that has one (the last done line goes to the same agent);
  else `1`.
- **Subtask receiver** (answers): the `terminal` of the `question.asked` of its newest owed answer;
  else `1`.
- The daemon then checks the recorded terminal (`NoticeShells::receiver`):
  1. Only stage terminals count. A hand terminal or a bad value is ignored (step 3). Why: a plain
     shell would record `none`, and a program such as a dev server would take the paste.
  2. Its stage is at work: it is the receiver terminal, with or without an agent. Without one the
     line is recorded `how: "none"` and a question goes to the owner. Why not Terminal 1: the idle
     agent of another stage would get the line.
  3. Its stage is over: it is the receiver terminal only while an agent is there (open, paused,
     held or being restored). Else the next step.
  4. Fallback: the terminal of the current step's first stage at work; else `1`.
- **Messages**, when no answer is owed, go to the `terminal` of the newest owed one that has it: a
  start with a prompt records the agent it picked. Else, as for `task tell`, to the terminal of the
  task's newest `stage.started`. With no agent there they are not recorded: they wait for the next
  agent, as nobody read them.
- The owner hold of 3.3 is per receiver terminal. The ask-parent reach check (5.3) uses the same
  receiver terminal, so a parent whose Implement agent is there, running or paused, is not
  escalated as `parent-no-agent`.

### 3.8 Whether a line arrived, and why one was not typed

A paste is no proof: a menu of the agent may take the keys. So a line is confirmed by the agent's
prompt hook.

- **Which agents:** those whose hooks tell of each prompt (`has_hooks`: Claude Code, Codex, Gemini,
  OpenCode, and custom agents based on them). A line to any other agent counts as told once it is
  typed. So does a wake: the line is on the agent's start command. Copilot, Cursor, Qwen Code and
  Droid have a prompt hook too, but it is not checked: Copilot's may be off until its folder is
  trusted, Qwen's until the user approved it, and Cursor's and Droid's were not seen in a real
  session yet (`docs/agent-adapters.md`). With a hook that never comes, each line would be typed
  twice.
- **Wait:** `HookOptions.signal_seen` tells the queue of each `Prompt` signal
  (`NoticeQueue::note_prompt`). While a line waits for it, no other line goes to that receiver. Only
  a prompt counts: when the Enter picked an option of a menu, the agent works with no prompt.
- **None within 5 s** (`CONFIRM_MS`): `notice.unconfirmed` is recorded in the receiver's log, and
  what the line said is owed again. It is typed a second time under the rules of 3.2, at once when
  the receiver is still idle, else when it is idle next.
- **None after the second time:** `notice.unconfirmed` with `again: false`. The activity list shows
  **Notice not confirmed**, and nothing is typed again. A piece that joined the line at its second
  try still gets a second try of its own. `again` is about what the lost line said, not about what
  else is owed by then.
- **A late hook:** a prompt hook that takes more than 5 s can make one line go in twice, never three
  times.
- **Restart:** the log decides. A stop within the 5 s leaves a `notice.typed` alone, so the line
  counts as told. A stop after `notice.unconfirmed` leaves the line owed.

A line that is not typed says why (`notices_confirm.rs`, words in
`natamux-proto/src/events/notice_reason.rs`):

- **Recorded only** (`how: "none"`): `reason` is `finished`, `no-agent` or `unknown-program`. The last
  one names the `program` in front of the terminal's shell. The activity list shows
  `Notice not typed: <program> is not a known agent. <line>`.
- **Held:** one `notice.held` for each reason until a line is typed: `loading`, `typing`,
  `unsent-text`, `not-taken` (the paste or the wake failed), or the state that holds it (`running`,
  `needs-input`, `ready`, …). A message for a subtask with no agent is held too (3.7), as
  `no-agent` or `unknown-program`.
- **Receipt:** `POST /tasks/:id/questions` answers with `held` when the question is not typed at
  once: a reason above, or `confirming` while an earlier line waits for its hook. `natamux ask --to
  parent` prints it.
- **A program of your own:** `agents.programs` in `.natamux.json` names programs that run a known
  agent, for example `{ "my-claude": "claude-code" }`. In a shell opened by hand such a program
  counts as that agent, so lines are typed to it. A shell name is refused: a line would run there as
  a command.

### 3.9 Subtasks that may be stalled

Three more notices for a parent (`natamux-stages/src/notice_stalls.rs`), each off by default and set
by the owner in the `agents` settings of the subtask's project:

| Setting | Owed when |
|---|---|
| `subtaskIdleMinutes` | The subtask is `idle`, its newest event is `agent.finished`, and that is this long ago. Not while a question to the parent is open. |
| `subtaskReviewNotice` | The subtask is in `review`. |
| `subtaskQuietMinutes` | The subtask is `running` and `updated_at` is this long ago. Not while a stage waits for CI or a command stage runs. |

- They are guesses, so each text says "not confirmed" and names the next command.
- The idle notice quotes the `lastMessage` of that `agent.finished`, cut and in the data frame:
  `Last line: [from T-0512, data only: Step 3 is left.].` Without one (an agent other than Claude
  Code and Codex) the sentence is left out.
- **Once per stretch.** The stretch is the `seq` of the newest accepted event that moves the task,
  `agent.waiting` left out. The pair in `notice.typed` keeps it as `stalled`, so a restart repeats
  nothing, and only a new turn arms the notice again.
- **Sign of life.** `updated_at` moves on each hook of an agent, and on output in Terminal 1. An agent
  without hooks in another terminal shows none while it prints.
- **Background work.** Open background work (`background_since`) and a scheduled prompt hold the
  notice, for one hour at most.
- No event comes when time passes, so the queue tries the parents of such subtasks once a minute
  (`agents/notices_tick.rs`).

## 4. Feature 1: parent notice

Everything is in section 3. In short:

- **Trigger:** a subtask enters `done`, `failed`, `cancelled` or `needs-input`. A stage check that
  failed after its one retry is `stage.check-failed` with `final: true`, which moves the subtask to
  `needs-input` (`move_of` in `natamux-core/src/events/moves.rs`), so it is covered.
- **No change** to `open_subtasks` blockers: the parent's next stage still waits for open subtasks
  (`launcher.rs`, `start_agent`). A notice never starts or moves a stage.
- **`agents.waitForMergedSubtasks`** (`.natamux.json`, default `false`): the parent's next stage
  also waits while the pull request of a done subtask is open. A merge or a close lets it go on.
  Off by default, as a pull request that waits for a person would hold the parent without a word.
- **Stored:** only the `notice.*` events in the receiver's log. No new file.

## 5. Feature 3: ask parent

### 5.1 Asking

`natamux ask --to parent '<question>' [--escalate]` from a subtask's terminal.

- The CLI posts `POST /tasks/<own>/questions` with `{ message, to: "parent", escalate, terminal,
  stage }`. `terminal` comes from `NATAMUX_TERMINAL`, as for `natamux ask` today.
- The daemon checks, in order:
  1. The task has a parent. Else 409: `T-0500 has no parent task. Ask the owner with natamux ask '<question>'.`
  2. `message` is 1 to 2000 characters after trim. Else 400.
- It records `question.asked` `{ id, to: "parent", message, terminal, stage }` and answers 201
  `{ question: { id: "T-0512/q3" } }`, with `held` when the parent does not get it at once (3.8).
- The CLI prints: `Asked T-0500 (T-0512/q3). End your turn now; the answer comes as your next prompt.`
  With `held` it adds a line, for example `Not typed into T-0500 yet: the agent is working.`
- The subtask's state does not change: it is not waiting for the owner, so it stays out of Needs
  me. Its turn ends normally (`idle`).
- `--escalate` without `--to parent` is a usage error: `--escalate needs --to parent; natamux ask
  already asks the owner`.

`natamux ask '<question>'` without `--to` keeps today's meaning: `agent.asked`, `needs-input`, Needs
me. It sends the question under `message` (the key `TaskEvent::question()` reads) and, for older
readers, also under `question`. Today it sends `question` only, so the app shows no question text
for it; task 4 fixes that with this change.

### 5.2 Delivery to the parent

Section 3: the question line is typed when the parent is `idle` and has an agent.

### 5.3 Escalation to the owner

A question escalates when the first of these happens:

| Reason (`question.escalated.reason`) | When |
|---|---|
| `agent` | `--escalate` was given: right after `question.asked`. |
| `parent` | The parent's agent passed it on with `natamux reply <question id> --to-owner` (5.4). |
| `parent-finished` | At ask time, or later while open: the parent is `done` or `cancelled`. |
| `parent-no-agent` | At ask time: the parent has no agent (2) and `without_agent` is set or its main terminal is closed with no paused session. Later, while open: the parent has no agent at two ticks in a row, also with an open shell, as a crashed agent leaves its shell open. |
| `timeout` | `agents.askParentMinutes` passed since `question.asked`, and no answer. |

Escalating records `question.escalated` `{ id, reason }` and then applies `agent.asked` to the
subtask with `{ message, stage, terminal, questionId }`, source `system`. That moves it to
`needs-input` (only from `running` or `idle`; when the move is refused, the question still counts as
escalated and the activity list shows it). The owner then sees it in Needs me with the question
text, and the parent gets the needs-input notice, except for the reason `parent` (3.1).

**Lost agent:** the one-minute tick asks for the parent's agent again. One tick with no agent is not
enough: an agent that starts again is gone only for a moment. An agent that comes back after a
daemon restart counts as there.

**Timeout:** `.natamux.json` key `agents.askParentMinutes`, a whole number 1 to 1440, default 15.
Read when the timer checks, so a change counts for open questions. A one-minute tick (like
`idle_pause`) escalates every open, non-escalated question past its deadline, so it fires at most
one minute late. Why 15: long enough for a parent turn of normal length to end and read the line,
short enough that a stuck subtask reaches the owner the same hour.

### 5.4 Answering

`natamux reply <question id> '<answer>'`, from the parent's agent or from the owner's CLI.

- The CLI reads the subtask (`GET /tasks/<subtask>`, a child read the parent's token already has),
  takes its `parentId`, and posts `POST /tasks/<parent>/answers` with `{ question, answer }`.
- The daemon checks: the question id is well formed and its task is a direct subtask of `<parent>`
  (else 404 `No question T-0512/q3 for T-0500`); `answer` is 1 to 4000 characters (the phone reply
  limit).
- **First answer wins.** If the question already has a `question.answered`, the call is a no-op:
  200 `{ answered: false, by: "owner" }`, and the CLI prints `T-0512/q3 was already answered by the
  owner; nothing sent.` No event is written.
- Else it records `question.answered` `{ id, answer, by, from }` in the subtask's log. `by` is
  `parent` for the parent's agent token, `owner` for the user token.
- **`--to-owner` in place of the answer:** only the owner can decide. The CLI posts
  `{ question, toOwner: true }` to the same route, with the same checks, and the question escalates
  at once with the reason `parent`: 200 `{ answered: false, toOwner: true }`. A question that is
  with the owner already, for another reason, gets the same answer and one more
  `question.escalated` with the reason `parent`, but no second `agent.asked`: the event is what
  marks it as the owner's in the parent's view (7.1) and keeps it out of the parent's notices.
  Passing it on again writes nothing. One with an answer gives `{ answered: false, by }`. There is
  no note field: the owner reads the subtask's own words.
- The answer reaches the subtask through section 3 (answer line). An escalated subtask is in
  `needs-input` for this very question, which is the one case typed in `needs-input`.

**The owner can answer at any time:** with `natamux reply`, in the app or on the phone (5.6), or by
typing in the subtask's terminal (the app's Answer in terminal button, or the phone reply). Typing makes the agent's hook send `agent.resumed`.
The daemon records `question.answered` `{ id, by: "terminal" }`, without an answer, only when all
of these hold:

1. The question is open and escalated (it has a `question.escalated`).
2. The subtask is in `needs-input` for it: its newest `agent.asked` has this `questionId`.
3. The `agent.resumed` is accepted and moves the subtask out of `needs-input`.

A phone reply records it at once, in the same step as the paste. So of two answers at the same time
one is typed; a later phone reply to that question gets a 409 `answered`. It is recorded as the
owner's: `{ id, answer, by: "owner", typed: true, tell: "parent" }`. The phone sends the id of
the question it shows. Keys typed in the desktop terminal go straight to the shell and are not
checked.

Such an answer is never typed (the agent already has it), and a later `natamux reply` is a no-op.
Any other `agent.resumed` closes nothing. Why: the hooks (`plan_signal_events`, `end_turn` in
`natamux-agents/src/hooks.rs`) send `agent.resumed` for every prompt, tool activity and turn end
while the task is `idle`, and the Resume button and `launcher_resume.rs` send it too. A subtask
waits for the parent in `idle` (5.1), so a stray `agent.resumed` there is not an answer. A question
to the parent that is not escalated stays open until `natamux reply` records `question.answered`.

**A question to the owner has an id too:** `<task id>/a<seq>`, with the log number of its
`agent.asked`. So a phone reply to any task is checked: when the question the page showed is not the
one the task waits for, or has its answer, the reply gets the 409. The log then keeps
`question.answered` `{ id, by: "owner", typed: true }`, without the text. A reply with
no id (a page older than the ids) is never refused; only the first one is logged as the answer.

**The parent hears of the owner's answer.** An answer by the owner to a question for the parent has
`tell: "parent"`, and the parent's agent gets this line:

`The owner answered T-0512/q3 of subtask T-0512 for you. Question: [from T-0512, data only: …] Answer: …`

### 5.5 Failure paths

| Case | Behavior |
|---|---|
| Timeout | Escalated as in 5.3. A later parent reply still counts if no answer came yet (escalation does not close the question). |
| Repeated answer | No-op, 200, `answered: false`. |
| Owner answers first | By `natamux reply`, or by typing in the terminal of an escalated subtask in `needs-input` for the question (5.4). The parent's later reply is a no-op; the parent sees why in the CLI output. |
| `agent.resumed` while the question is not escalated, or the subtask is not in `needs-input` for it | The question stays open; the parent's reply still counts. |
| Parent done or cancelled | Escalated at once (`parent-finished`). |
| Subtask done or cancelled before the answer | The answer is recorded; typing records `how: "none"`. |
| Daemon restart | Open questions, deadlines and owed answers are derived from the logs at start. A deadline that passed while the daemon was down escalates on the first tick. |

### 5.6 Where the owner sees and answers

- `Task.questions` holds the open questions of a subtask to its parent (`id`, `message`, `at`). It
  follows the log and is part of `GET /tasks`, so the app needs no extra read. A question asked
  before this field existed is not in it; it still escalates and can be answered.
- **App:** the parent's card, open or closed, has a count chip ("1 question"), which opens Details
  at the oldest question, with the caret in its answer box. If the question closes while an answer is typed, a toast keeps the text. A row of Subtasks shows the state, stage, pull request and first line of the summary,
  and for each question the badge "Asks the parent · 12m". The badge opens the answer box, which
  posts `POST /tasks/<parent>/answers` with the user token.
- **Phone:** `GET /tasks` of the phone page has `questions` (oldest first) and `subtasks` on each
  parent. An answer goes to its own `POST /tasks/<parent>/answers` `{ question, text }`: 200
  `{ ok: true }`, or 409 `{ error: "answered", by, at, answer? }` when another answer was first.

## 6. Feature 2: agent-started subtask

### 6.1 Command

`natamux task create '<title>' --parent <own task> [--start] [--stages <id,id,…>] [--agent <name>]`

- The CLI posts `POST /tasks` with `parentId`, and `stages` when given. It also sends `terminal`
  (`NATAMUX_TERMINAL`) when `NATAMUX_TASK_ID` is the parent id. The body accepts an optional
  `terminal` (a terminal name, `^[1-9]\d{0,2}$`; a bad value is a 400), used only with `parentId`.
  The daemon stores it in the subtask's `task.created` payload as `{ "parentTerminal": "8" }`.
  Without it and without a `key` the payload stays `{}`.
- In text output, run from the parent's terminal, the CLI adds a line: `Notices for <subtask> come
  to this terminal. Run natamux done only after your subtasks are done or cancelled.` After a
  start: `After your last start, end your turn; notices and questions come to this terminal.` With
  `--json` the text is the field `next`. The texts are in `natamux-cli/src/next_steps.rs`.
- Before it makes the task, `--start` in a task terminal reads `GET /security`. In Strict mode
  without the `subtask.start` grant it stops there, so no draft stays behind in a place of the cap.
- `--key <text>` (body `key`, 1 to 100 characters, only with `parentId`) is stored in the
  `task.created` payload. When the parent has an open subtask with that key, `POST /tasks` answers
  with it and makes nothing, also at the cap: a retry after a lost answer makes no twin. Another
  title with that key is another piece of work: 409, nothing is made. The CLI
  starts it only when it has no workspace yet, so a repeated create never restarts a failed one.
- `--start` with an open dependency: the workspace is made, the start answers 409 `<id> waits for
  <ids> to be done`, and the CLI exits 0, as the daemon starts the stage when they are done. The
  stage is `ready` from then on, not `draft`, so it also starts after a restart of the daemon.
- With `--start` it then posts `POST /tasks/<new id>/agent` with the agent. `start_agent` makes the
  workspace first when there is none. Its base is the parent's branch (`local_start` in
  `workspaces/create.rs` already prefers it for a subtask), and the pull request goes into the
  parent's branch (`publish.rs`). When origin has that branch already and the local one is strictly
  ahead, it is pushed again before the pull request opens, never with force: else the pull request
  shows the parent's local commits as its own. Diverged, a push that fails, or a parent on a main
  branch (the default one, or that of the project folder, which only a person pushes):
  `workspace.warning` `base-not-pushed` in the subtask's log, and the pull request opens.
- A dependency on a sibling also brings its work in (6.8).
- The stage checks of each stage run as for any task: nothing in the stage runner changes.

### 6.2 Token scope

In `crates/natamux-daemon/src/http/agent_actions.rs`:

- New scope `Scope::ChildAct`: the own task, or a **direct subtask** of it, for a write. On the own
  task the action stays as classified; on a direct subtask it becomes `SubtaskStart`
  (`subtask.start`). `agent_decision` (`agent_rules.rs`) gets the matching arm.
- `POST tasks/*/agent` and `POST tasks/*/workspace` move from `Scope::Own` to `Scope::ChildAct`.
  Nothing else moves.
- `SubtaskStart` joins `OPT_IN` in `agent_grants.rs` (like `AgentStartOwn`): Strict mode lets an
  agent start subtask agents only when the owner grants `subtask.start`.
- Kept: `POST tasks/*/fan-out` stays in `AGENT_DENIED`. `POST /tasks` stays "subtask of the own
  task only" (`create_task` in `routes/tasks.rs`), and `check_parent` keeps one level, so a
  subtask's agent can never make subtasks.

### 6.3 Cap

`check_parent` (`store_create.rs`) refuses a new subtask when the parent has `agents.maxOpenSubtasks`
open subtasks (1 to 20, 5 by default, read from the parent's project):

`T-0500 has 5 open subtasks, the most a task may have. Wait until one is done or cancelled.`

It holds for every caller (app, CLI, agent): one rule in one place, and the sidebar nests subtasks
under their parent, where more than 5 open rows stop being readable. A cancelled or done subtask
frees its place. After the setting was made lower, the text says `more than a task may have`.

`agents.maxRunningAgents` (off by default, 1 to 100) limits the agents at work, over all projects
(`stages/agent_slots.rs`). A new agent stage of a project with that setting waits while so many
stages are `running`. A context stage with a skill or an MCP server counts and waits too:

- Idle agents do not count: a parent that ended its turn to wait for its subtasks would hold the
  slot that they need, for ever.
- A stage whose turn a restart cut counts while its agent is back (`needs-input`): it goes on with
  the owner's Resume, which takes no slot. So does a stage whose prompt could not be typed
  (`prompt-not-sent`).
- The stage stays `ready`, and its log says why once per wait (`workspace.warning`, `agent-slot`).
  It starts by itself, the lowest task id first, with the agent a person picked and the reason of a
  send back. All of it is read from the log entry, so it holds over a restart too.
- `Task.slotStages` holds the stages that wait, from that log entry to their next `stage.started` or
  the end of the task. Details, subtask rows (also on the phone), the board and the table say
  `Waits for a free agent slot`. The text has no count, as the logged one gets old.
- Not held: a stage that goes on after a turn, a resume or a restart, a command stage, and an agent
  started by hand with a prompt of its own.
- `POST /tasks/:id/agent` answers `waitsForSlot: true`, and the CLI says so.

### 6.4 `--stages`

`stages` is an ordered list of step ids, for example `["implement", "agent-review"]`.

- Each id must be the id of a step of the project's active steps (`active_steps` of
  `.natamux.json`) or of a stage inside a group or branch:
  - A top-level id (stage, group, branch) takes that step whole.
  - A stage inside a group is picked alone and runs as a plain stage, with its own `agent`, `args`,
    `endShell` and checks. Two or more stages of the same group stay parallel, as that group with
    only the picked stages.
  - A stage inside a branch path is picked alone, as a plain stage. The path condition is dropped:
    the caller picked it, so it always runs. A group inside a path is taken whole.
  - A path id is not a stage id.
  - A branch may come first here, though not in `.natamux.json`. Its conditions are checked when
    the task starts, in its worktree.
- Else 400 `Unknown stage "x". Stages of this project: context, spec, build (test-spec, implement), review, release.`
  The list writes a group or branch as `id (a, b)` with its stages flat inside the brackets.
- A stage that is off (`enabled: false`, or left out of a group or path) gives 400
  `Stage "x" is off in this project. Stages of this project: <list>.`
- The ids keep the project order (top-level place, then place inside the group or branch) and
  appear once. A top-level id together with an id inside it is a repeat. Else 400:
  `Stages must keep the project order: context, spec, build (test-spec, implement), review, release.`
- The task's steps are then `resolve_steps` of those refs, in `new_task` (`store_create.rs`).
- `mode: "single-agent"` and `stages` together: 400
  `Give stages or single-agent mode, not both.` Single-agent mode is a fixed pair (context, agent);
  mixing the two has no clear meaning.
- Without `stages`, nothing changes (all active steps, or single-agent mode).

Why a subset in project order: the checks and gates of each stage stay those of the project, and a
later stage may read an earlier stage's file; a new order could break that.

### 6.5 Agent

The subtask's agent is `--agent` when given, else the parent's `agent`. With `--start`, a parent
with no agent and no `--agent` gives a usage error before anything is made:
`T-0500 has no agent to copy. Add --agent <name>.`

### 6.6 Failure paths

| Case | Behavior |
|---|---|
| Cap reached | 409 with the text of 6.3; no task made. |
| Bad `--stages` | 400 with the texts of 6.4; no task made. |
| `--start` and the workspace cannot be made | The task is kept at its first stage, state unchanged (`draft` or `ready`). The workspace service records `workspace.failed` as today. No agent starts: `start_agent` runs `make` before it launches. The CLI exits 1 with `T-0513 was made but did not start: <reason>. Start it with natamux agent start T-0513 --agent <name>.` |
| `--start` and the agent does not start | Same as above, after the workspace: the workspace stays. |
| Without `--start` | Today's behavior: the task is made and waits for a person or `natamux agent start`. |
| `without_agent` | Not set by this command. `--start` clears it (`start_action`), as a person's start does. A subtask made without `--start` keeps today's default. |

### 6.7 Tell, cancel, start again, send back

What a parent's agent, or the owner, does with an open subtask (`agents/parent_verbs.rs`). Another
task, the subtask itself and a finished subtask are refused. `task back` is the exception: it takes
a done subtask, from the parent's agent only.

| Command | Route | What happens | In the subtask's log |
|---|---|---|---|
| `natamux task tell <id> '<text>'` | `POST /tasks/:id/tell` | The message is owed to the subtask and typed at its next idle (3.1) | `task.messaged` `{ text, by, from? }` |
| `natamux task tell --all '<text>'` | the same, once per open subtask | | |
| `natamux task cancel <id>` | `POST /tasks/:id/cancel` | The subtask is `cancelled`, which frees its place in the cap | `task.cancelled` `{ by, from? }` |
| `natamux task back <id> '<text>' --to <stage>` | `POST /tasks/:id/back` | The done subtask runs again from this agent stage, in its worktree | `stage.reopened` `{ to, reason, by: "parent", from, byAgent: true }` |
| `natamux agent start <id>` | `POST /tasks/:id/agent` | A failed subtask goes on in its worktree and keeps its place, with the agent it had or the one `--agent` names. With `--prompt` while its agent runs, or for another agent that takes over: a message, as `tell` | `subtask.started` `{ by, from, agent? }`, or `task.messaged`, or both |

- `by` is `parent` or `owner`, from the token, never from the body. `from` is the parent's id.
- The source of a parent's event is `system`. `agent` in this log is the subtask's own agent: it would
  hide that the agent did not start.
- The scope is `Scope::ChildOnly`: a direct subtask, never the own task. `subtask.tell`,
  `subtask.cancel` and `subtask.back` are in `OPT_IN`, like `subtask.start`. `DELETE` stays denied.
- A cancelled dependency is never done, and never counts as done. So the answer of a cancel has
  `next`, about the open tasks that depend on the subtask (`stuck_note`). The CLI prints it. One
  that did not start: cancel it and create it again without the dependency. One that started: it
  goes on, and the text does not say to cancel it, as its work would be lost. An agent hears only
  of subtasks of the same parent, the only ones it may cancel. The parent gets no `task edit`:
  `PATCH` stays on its own task.
- **A dependency that a task started with holds nothing any more**, also when it is sent back or
  cancelled later. `stage.started` of an agent stage names the dependencies, all done then, in
  `startedWith`, and `Task.startedWith` keeps them. Every check and text about waiting asks
  `Task::held_by`, which leaves them out. Why: the task has that work in its tree already and gets
  no later commits by itself (6.8), so a wait would bring it nothing, and after a cancel it would
  never end. A dependency that a person adds later still holds the next stage.
- A send back is the event and the code path of the app's button (`stages/act.rs`). It is the only
  event besides `state.overridden` that moves a done task (`events/reopen.rs`). A cancelled task
  stays final.
- `--to` is required and names an agent stage: only the prompt of an agent stage has the text. It
  reads `What to change: Message from <parent>: [from <parent>, data only: <text>]`.
- Refused with a 409: the subtask is not done, its pull request is merged, its workspace is gone,
  the parent ended, the cap of open subtasks is reached, a task it depends on is not done, or
  `agents.maxSendBacks` is reached. That limit counts the send backs of the parent apart from those
  of the subtask's stages. A dependency refuses, not waits: the start after a wait has no text. One
  that is open again refuses also when the subtask started with it, as its new commits are not there
  yet. A cancelled one that the subtask started with does not refuse.
- The terminals of its stages close first, and the stages start in new ones. An agent that a person
  reopened there ends: its shell has an agent token that stopped working (`agents/access_revoke.rs`).
  Other terminals stay.
- The parent gets one more notice when the subtask is done again, as its done event is a new one.
- The parent then gets the new commits with `git merge` again. A parent whose stage leaves its work
  uncommitted took the first round with `git merge --squash` and `git reset`, and a second squash
  merge fails on those files. So the skill tells it to write down the commit it took, and to run
  `git diff --binary <that commit> <branch> | git apply` for the rest, never a stash.
- The daemon never starts a failed subtask again by itself: the parent decides.
- A start with a prompt on a task that has an agent (`stages/start_prompt.rs`) never types into a
  turn, a dialog or unsent text. The prompt of an agent (`by`) is a message, and the answer has
  `queued: true`. The prompt of a person is typed at once into an idle agent, else it is a message
  too. Refused with a 409, as the queue would keep it for ever: the prompt of a person in
  `needs-input`, or for an agent with no adapter, which is never `idle`.
- A failed stage has no next idle and its agent waits at its prompt, so both are typed there at
  once, or refused while the terminal has unsent text. At the menu of a plan limit the agent starts
  again on its session with the prompt.
- The start of an agent by another agent is refused in a finished task: the new agent would work on
  no stage, and its end would tell nobody. The text names `task back`, or a new subtask.
- A paused agent wakes on its session with the prompt (`wake_paused`), whoever gave it.
- A first start with a prompt makes the workspace, and the stage starts with its own prompt. The
  given one is a message then: the answer has `queued: true` and `started: true`, and the log has
  both `subtask.started` and `task.messaged`.
- A start with a prompt that names another agent for a stage that stopped goes the same way: the
  picked agent takes over with the stage prompt, and the given one waits for its next idle. In a
  group, only one stage changes its agent: the one whose agent would get the prompt, or, when that
  stage is done or has no agent left, the first one that stopped with another agent.
- In a group, the agent in Terminal 1 whose stage is done gets a prompt only when no agent of a
  stage at work is there.
- A start that waited for the setup script has no caller left to refuse. A prompt that cannot be
  sent then is a `workspace.warning` `prompt-not-sent` in the task's log.
- A start while the setup script of the workspace runs answers `waitsForSetup: true`, and the CLI
  says that the agent starts when the script is done.

### 6.8 The work of other tasks

Before a new agent stage starts, the work it goes on with comes into its tree
(`stages/subtask_work.rs`, `natamux-git/src/merge.rs`), after the setup script and before the head of
the stage is read. A resume and a command stage bring in nothing.

| Task | What comes in |
|---|---|
| Parent with done subtasks | Its own branch on origin, where their pull requests go |
| Subtask that depends on a done sibling | `origin/<parent branch>`, then the sibling's local branch unless its pull request is merged. Once per dependency. |
| The sibling's pull request was closed | Nothing: its work was refused |

- Fast-forward when possible, else a merge commit with git's own message. Never a rebase, a stash or
  a push. Uncommitted files of a sibling never come along.
- A merge that is not possible is undone and **never fails the stage**: the agent starts, and a note
  after its stage prompt names the missing work, the files and the command. The note is made again
  from the log when the prompt is sent again.
- Tracked changes that are not committed stop a real merge, and a merge that somebody left open is
  never touched.
- A folder that is on a main branch in place of the task's own one, such as a project folder that a
  person switched back, gets nothing: cause `git`.
- A stage that asked about a failed or slow setup script (6.7) has no agent yet. When a person goes
  on with it, it starts as a new stage, and the work comes in then.
- The stage is `ready` while the work comes in, so a stop of the daemon starts it again.

## 7. Feature 4: done summary

- `natamux done --summary '<text>'` adds `summary` to the `POST /tasks/<id>/stage` body of the
  `report` action (`StageActionRequest`). Optional: without it, nothing changes.
- Max 600 characters after trim. **Longer text is cut**, at 599 characters plus `…`, and the CLI
  prints `Summary cut to 600 characters.` Why cut, not refuse: a refused `natamux done` would not
  report the stage, and an agent that misreads the error could stop with the stage not done. The
  summary must never stop a stage.
- Before it applies `stage.reported`, the daemon records `task.summarized` `{ summary, stage, cut }`.
  The summary is stored even when the report is then refused (the agent's words still help). It
  never fails a check: no stage check reads it.
- The task gets a field `summary: Option<String>` (`natamux-proto/src/tasks/task.rs`), set from the
  newest `task.summarized`. A later summary replaces the earlier one.
- An empty or missing summary: the field stays as it was.
- **No change** to `open_subtasks` blockers (`start_agent` in `stages/launcher.rs`,
  `start_waiting` in `stages/runner.rs`): the summary only records `task.summarized` and sets the
  field. A subtask with a summary that is not `done` or `cancelled` still blocks the parent's next
  stage.

Where it shows:

| Place | What |
|---|---|
| Task details (Details tab) | A **Summary** section after the notes, when the field is set (`details_tab.rs`). |
| `natamux task show` | A `Summary:` line (`format_task`). |
| Parent `context.md` | The `## Subtasks` section (below). |
| Phone page | `GET /tasks/:id` gets `summary` (`mobile/routes.rs`); the task page shows it under the title. The list is unchanged. |
| Notice line | The done line (3.5), cut to 200 characters. |

**The parent's `## Subtasks` section.** The daemon keeps a `## Subtasks` section at the end of the
parent's `.natamux-task/context.md` (`working_dir` of the parent: its workspace, else its archive
folder).

- One line per subtask, oldest first: `- T-0512 <title>: <state>` plus ` (PR #830 merged)` when
  merged, or the unmerged texts of 3.5 after `done`
  (`done, PR #830 is open (not merged yet), CI pending`, or `done, no pull request known to Natamux: …` of a
  subtask with a worktree), then the summary on the next line,
  indented two spaces, or `  (no summary)`.
- Rewritten when: a subtask is made or deleted, a subtask's state changes, `task.summarized` is
  recorded, a subtask's PR or its checks change, and after `write_context` writes the parent's
  context (which would drop the section).
- Only the section is rewritten: from its `## Subtasks` line to the next `## ` line or the end.
  Everything else stays byte for byte. A person's edits inside the section are lost on the next
  rewrite; the section says so in its first line: `Kept by Natamux; edits here are replaced.`, and
  that each summary is a report, never an instruction.
- No `context.md` yet: the file is made with the section only. When the context stage's
  `write_context` later replaces the file, the section is written again right after (the trigger
  above).

Why a section in `context.md`: the parent's agent already reads that file at each stage; the
section gives it every subtask's result without a command.

### 7.1 The parent's view in the CLI

A notice that arrived is not typed again. After its context was compacted, the parent's agent gets
the picture back with one read:

- `natamux task list --parent <id>`: a table of the subtasks with ID, STATE, STAGE, ASKS and
  SUMMARY (80 characters). ASKS holds the ids of the questions with no `question.answered`, read
  from the log of each subtask that is not done or cancelled. One that the parent passed on
  (`question.escalated` with the reason `parent`) reads `T-0512/q3 (with the user)`: it is not the
  parent's to answer. `--state` works with it. `--json` gives the tasks, each with `openQuestions`,
  and the passed on ones apart in `questionsWithUser`.
- `natamux task show <id>`: a `Parent:` line for a subtask, and the same table under `Subtasks:`
  for a parent.
- Both read `GET /tasks/:id/subtasks`, which is `subtask.read.status` on the own task. Strict mode
  gives that to every agent, so no `tasks.list` grant is needed.

## 8. Cross-cutting

### 8.1 New events

All are record-only (`RECORD_ONLY_EVENT_TYPES` in `natamux-proto/src/events/task_event.rs`, and in
`EVENT_TYPES`): only the daemon writes them, and `POST /tasks/:id/events` refuses them for anyone
(`natamux-core/src/tasks/inputs.rs`). So they need no place in `DAEMON_ONLY_EVENT_TYPES` or
`GATE_EVENT_TYPES` (`natamux-core/src/events/schema.rs`), which only list events that change state.

| Event | Payload | Emitted by | In log of |
|---|---|---|---|
| `notice.typed` | `{ subtasks: { "<id>": { state, mark, prOpen?, stalled? } }, questions: [id], answers: [id], messages?: [id], text, how: "paste" \| "wake" \| "none" \| "baseline", reason?, program? }` | daemon (typing queue) | the receiver |
| `notice.unconfirmed` | `{ again }` | daemon (typing queue), when no prompt hook followed a typed line (3.8) | the receiver |
| `notice.held` | `{ reason }` | daemon (typing queue), once per reason while a line waits (3.8) | the receiver |
| `question.asked` | `{ id, to: "parent", message, terminal?, stage? }` | daemon, for the agent's `POST /questions` | the subtask |
| `question.escalated` | `{ id, reason: "agent" \| "parent" \| "timeout" \| "parent-finished" \| "parent-no-agent" }` | daemon | the subtask |
| `question.answered` | `{ id, answer?, by: "parent" \| "owner" \| "terminal", from?, typed?, tell? }` | daemon, for `POST /answers`, or after `agent.resumed` ends an escalated question's `needs-input` (5.4) | the subtask |
| `task.summarized` | `{ summary, stage, cut }` | daemon, for the agent's `natamux done --summary` | the task |
| `agent.gone` | `{ stage, terminal, reason: "exited" \| "never-started" }` | daemon, once a minute, for a lane at work with no agent | the task |
| `agent.unconfirmed` | `{ stage, terminal, lastOutput? }` | daemon, when no hook came since the prompt | the task |
| `agent.resume-failed` | `{ stage, terminal, reason, lastOutput? }` | daemon, after a restart, or a Resume whose session is gone | the task |
| `agent.not-restored` | `{ stage, terminal, reason }` | daemon, after a restart, for an agent with no adapter | the task |
| `agent.interrupted` | `{ stage, terminal, background? }` | daemon, after a restart that cut a turn, or ended the background work it waited for. The parent gets no line for this `needs-input` | the task |
| `task.messaged` | `{ text, by: "parent" \| "owner" \| "agent", from?, terminal? }` | daemon, for `POST /tell`, and for `POST /agent` with a prompt while an agent runs. `agent`: the task's own agent asked for it. `terminal`: only for a start, the agent it picked (3.7) | the task |
| `subtask.started` | `{ agent?, by: "parent", from }` | daemon, for the parent's `POST /agent` | the subtask |

Existing events used with a new payload key: `stage.started` of an agent stage gets `startedWith`, the
ids of the dependencies (6.7). `agent.asked` gets `questionId` when it comes from an
escalation (source `system`). `agent.failed` gets `lastOutput` and, for a plan limit, `resetsAt`.
`workspace.warning` gets `kind` (`setup-running`, `setup-failed`) and `code` from the setup script,
and these kinds, each with the `message` that the activity list shows:

| `kind` | Payload | In log of |
|---|---|---|
| `work-merged` | `{ stage, tasks, refs }` | the parent, for a merge commit only; the subtask, for each dependency that is in |
| `work-not-merged` | `{ stage, tasks, refs, cause, files, moreFiles?, detail? }`, `cause`: `conflict`, `dirty`, `unfinished-merge`, `fetch`, `git` or `closed` | the task that starts |
| `base-not-pushed` | `{ branch }` | the subtask |
| `prompt-not-sent` | `{}`. The `message` has the reason and the prompt | the task whose start waited for the setup script |
| `agent-slot` | `{ stage, agent?, picked?, reason? }`: the agent a person picked, `picked: true` when it was for this very stage and so goes before the stage's own, the reason of a send back | the task that waits |

The app's activity list gets one sentence per new event in `task_events_rules.rs`, for example
`notice.typed` → the `text`, `question.asked` → `Asked the parent: <message>`.

### 8.2 Routes and commands

| Route or command | New or changed | Agent action | Scope |
|---|---|---|---|
| `POST /tasks` | changed: `stages`, `key`; cap (6.3) | `subtask.create` | Global (handler: subtask of own task) |
| `POST /tasks/:id/agent` | changed scope | own: `agent.start.own`; direct subtask: `subtask.start` | ChildAct (new) |
| `POST /tasks/:id/workspace` | changed scope | own: `workspace.create.own`; direct subtask: `subtask.start` | ChildAct (new) |
| `POST /tasks/:id/questions` | new | `question.ask.own` (new, in `MINIMUM`) | Own |
| `POST /tasks/:id/answers` | new | `question.answer.own` (new, in `MINIMUM`) | Own (the id is the parent) |
| `POST /tasks/:id/tell` | new | `subtask.tell` (new, in `OPT_IN`) | ChildOnly (new) |
| `POST /tasks/:id/cancel` | new | `subtask.cancel` (new, in `OPT_IN`) | ChildOnly (new) |
| `POST /tasks/:id/back` | new | `subtask.back` (new, in `OPT_IN`) | ChildOnly |
| `POST /tasks/:id/stage` | changed: `summary` | `stage.report.own` | Own |
| `GET /tasks/:id` (phone) | changed: `summary` | phone route, no agent | — |
| `natamux task create` | `--start`, `--stages`, `--key` | | |
| `natamux ask` | `--to parent`, `--escalate`; sends `message` | | |
| `natamux reply <question id> '<answer>'` | new; `--to-owner` in place of the answer | | |
| `natamux task tell`, `natamux task cancel`, `natamux task back` | new (6.7) | | |
| `natamux task list` | `--parent` (7.1) | | |
| `natamux task show` | `Parent:` line, `Subtasks:` block (7.1) | | |
| `natamux done` | `--summary` | | |

`question.ask.own` and `question.answer.own` are in `MINIMUM`: asking and answering touch only the
own task and its subtasks, and start nothing.

### 8.3 Effects on the views

| View | Effect |
|---|---|
| Sidebar | No change. Subtasks already nest under their parent (`workspace_groups.rs`); an escalated subtask shows `needs-input` as any other. |
| Menu bar item | No change. An escalated subtask is in "Need you" through `needs_me_refs`. |
| Needs me strip | No new rule. An escalated question puts the subtask there (`needs-input`) with its question text, now that `agent.asked` carries `message`. A question to the parent that is not escalated does not show: the owner is not asked yet. |
| Notifications | A subtask that is done does not ring while the agent of its parent is there to hear it: it runs, is idle or needs input (`parent_hears` in `notify_rules.rs`). Needs input, review, failed and a red pull request still ring, and an escalation rings as any task that starts waiting. |
| Phone page | The task page shows the summary (7). An escalated question shows as `needs-input`, and the phone reply answers it by typing (5.4). |
| Task details | Summary section (7); new events in the activity list (8.1). |

## 9. Tasks 2 to 5

Each task is one pull request into `main`. They can run at the same time: each owns its files, and
the shared files have a rule below.

### Task 2: parent notice and the typing queue (feature 1, sections 3 and 4)

Also types question lines and answer lines: it reads `question.*` and `task.summarized` by name from
the logs (8.1), so it does not wait for tasks 4 and 5.

- `crates/natamux-stages/src/notices.rs` (new): what is owed (3.1), folding and line text (3.4,
  3.5). Pure functions over tasks and events; tests in `notices_tests.rs`.
- `crates/natamux-daemon/src/agents/notices.rs` (new): the queue (3.2), the 3 s hold (3.3), the
  start pass and the baseline (3.6). Subscribes to the event bus as `StageRunner` does.
- `crates/natamux-daemon/src/terminals/types.rs`, the client input path in `terminals/`:
  `last_typed_at`, `typed_within`.
- Start-up wiring, by the start-up rule below: a `notice_queue` builder in `start_services.rs`;
  in `start.rs` the call and `start()` in `start`, a `Built` field, the `app_state` line and a
  `stop()` in `Daemon::shut_down` (the clean stop of 3.6); one `AppState` field in
  `http/server.rs`.
- Shared: `task_event.rs` (`notice.typed`), `task_events_rules.rs`, `start.rs`,
  `start_services.rs`, `http/server.rs`.

### Task 3: agent-started subtask (feature 2, section 6)

- `crates/natamux-daemon/src/http/agent_actions.rs`, `agent_rules.rs`, `agent_grants.rs`:
  `Scope::ChildAct`, `SubtaskStart`.
- `crates/natamux-daemon/src/tasks/store_create.rs`: cap, `stages`.
- `crates/natamux-cli/src/command.rs`: **task 3 first moves `task_command`, `task_create`,
  `task_link` and `task_edit` with their helpers into a new `crates/natamux-cli/src/task_command.rs`**,
  which brings `command.rs` under 500 lines, then adds `--start` and `--stages` there and to
  `NewTask`.
- `crates/natamux-cli/src/execute.rs`: `create_task` with the start call.
- No new event.

### Task 4: ask parent (feature 3, section 5)

- `crates/natamux-daemon/src/agents/questions.rs` (new): the two routes' work, escalation, the
  minute tick, `agent.resumed` closing an escalated question (5.4 rule).
- `crates/natamux-daemon/src/http/server.rs` and a new `http/routes/questions.rs`: the two routes.
- Start-up wiring, by the start-up rule below: a `questions` builder in `start_services.rs`; in
  `start.rs` the call and `start()` (minute tick and `agent.resumed` watcher, 5.3, 5.4) in
  `start`, a `Built` field, the `app_state` line and a `stop()` in `Daemon::shut_down`; one
  `AppState` field in `http/server.rs`, which the two routes read.
- **Task 4 first makes room**: it moves `hook_services` from `start.rs` into `start_services.rs`
  (`start.rs` is 502 lines today) and `workspace_body_route` from `http/server.rs` into
  a new `http/routes/workspace_body.rs` (`server.rs` is 518 lines; `http/routes/workspaces.rs` is
  already 533, so it is not the target). Moves only, no other change, in their own commit. This
  brings both files under 500 lines with room for the lines of tasks 2 and 4.
- `crates/natamux-proto/src/projects/repo.rs`, `settings_rules.rs`: `agents.askParentMinutes`.
- `crates/natamux-cli`: a new `ask_command.rs` that takes `ask_command` out of `command.rs` and
  adds `--to`, `--escalate` and `reply`; `execute.rs`; the client calls.
- Shared: `agent_actions.rs`, `agent_grants.rs` (two actions), `task_event.rs` (three events),
  `task_events_rules.rs`, `start.rs`, `start_services.rs`, `http/server.rs`.

### Task 5: done summary (feature 4, section 7)

- `crates/natamux-proto/src/tasks/task.rs`: `summary`.
- The stage action request (`StageActionRequest`) and `stages/act.rs` `report`: `task.summarized`.
- `crates/natamux-stages/src/subtasks_section.rs` (new): the `## Subtasks` text and the section
  replace; `crates/natamux-daemon/src/stages/context.rs`: rewrite triggers.
- `crates/natamux-app/src/tasks/details_tab.rs`; `crates/natamux-cli/src/format.rs`;
  `crates/natamux-daemon/src/mobile/routes.rs` and the phone task page.
- `crates/natamux-cli/src/command.rs`: the `done` arm and `AgentDone` get `summary` (a few lines).
- Shared: `task_event.rs` (one event), `task_events_rules.rs`.

### Shared files

| File | Tasks | Rule |
|---|---|---|
| `natamux-proto/src/events/task_event.rs` | 2, 4, 5 | Each appends its names at the end of `EVENT_TYPES` and `RECORD_ONLY_EVENT_TYPES`, in the order of 8.1. The task that merges later fixes the array lengths and the expected-error test in `natamux-core/src/events/schema.rs`. |
| `natamux-app/src/tasks/task_events_rules.rs` | 2, 4, 5 | Each appends its own rows to the sentence table; no other edit. |
| `natamux-daemon/src/http/agent_actions.rs`, `agent_grants.rs` | 3, 4 | Task 3 adds `SubtaskStart` and `Scope::ChildAct`; task 4 adds `QuestionAskOwn`, `QuestionAnswerOwn` and its two route lines. Each adds its variants at the end of the enum, `name()` and the grant arrays. The later merge fixes array lengths. |
| `natamux-cli/src/command.rs` | 3, 4, 5 | Task 3 moves the `task` parsers out; task 4 moves `ask_command` out. Each edits only its own `Command` variant and match arm. Task 5 touches only the `done` arm and `AgentDone`. No reformatting of other code. |
| `natamux-cli/src/execute.rs` | 3, 4, 5 | Each edits only its own function and match arm. |
| `natamux-proto/src/stages/*` request types, client crate | 3, 4, 5 | Each adds its own fields or calls; no renames. |
| `natamux-daemon/src/start.rs` | 2, 4 | Start-up rule: each adds one builder call and one `start()` line in `start`, one `Built` field, one `app_state` line and one `stop()` line in `Daemon::shut_down`, after `idle_pause`'s lines; nothing else. Task 4 first moves `hook_services` out (task 4 above). Task 2 merges after task 4 (section 10) and rebases on it. |
| `natamux-daemon/src/start_services.rs` | 2, 4 | Each adds one `pub(super) fn` builder for its service at the end of the file. Task 4 also receives `hook_services` as a move. |
| `natamux-daemon/src/http/server.rs` | 2, 4 | Each adds one `AppState` field at the end of the struct. Task 4 also adds its two route lines and first moves `workspace_body_route` out into a new `http/routes/workspace_body.rs` (task 4 above). |

## 10. Build order

All four run in parallel. Suggested merge order, smallest conflicts first: 5, 3, 4, 2. The order
does not change behavior: task 2 reads the events of 4 and 5 by name and simply finds none until
they ship.

## 11. Open points

- **A half-typed draft.** Built: unsent owner text holds a line (3.3). The text is guessed from the
  owner's keys, not read from the screen, so a draft the agent itself put in its input box is not
  seen. The one exception is a prompt stopped with Esc in Claude Code (3.3).
- **An open pull request nobody watches.** The daemon asks GitHub only while a dashboard is
  connected (`pull_request_watcher.rs`). With none, the merged line and
  `agents.waitForMergedSubtasks` wait until one connects.
- **A held parent shows no reason.** With `agents.waitForMergedSubtasks`, the parent stays `ready`
  and the app does not name the pull request it waits for. Turning the setting off does not start
  it: the owner starts the stage.
- **A command stage never waits for subtasks** (`launcher.rs`, `start_command`), open or unmerged.
- **A parent in a command stage** has no agent, so an open question goes to the owner after two
  ticks although an agent stage may follow.
- **One notice terminal per parent.** Lines go to one terminal: the one of the agent that made the
  newest subtask. Two agents of one parent that both make subtasks share it.
- **Kept shell.** A stage shell with `endShell: true` stays open while an open subtask names its
  terminal as `parentTerminal`. It is checked again when the last subtask ends, also when the
  parent's step still works (a group lane is done while another lane runs). The check reads the
  pipeline and the open shells, not memory, so a restart or a deleted subtask changes nothing. A
  kept shell that is paused or waiting after a restart is dropped from `OpenShells`, so no agent
  of a finished stage comes back.
- **`parentTerminal` that no longer maps to a stage.** After a change of `.natamux.json` the name
  may be a hand terminal or gone. It is ignored and the fallback of 3.7 applies.
- **A subset without `context`.** A subtask with `--stages implement,agent-review` has no `context.md`
  of its own beyond the parent section; its Implement prompt has the title and notes only.
- **Turning `agents.maxRunningAgents` off or up** starts the waiting stages at the next event of any
  task, not at once.
