# Troubleshooting

Look first at the history of the task: `natamux events T-0001`, or **Details > Activity**. The log of the daemon is `logs/daemon.log` in the app folder (see `natamux skill security`).

| What happens | Do this |
|---|---|
| `NATAMUX_TOKEN is not set` | In a task: open a new terminal in the task. Outside one: Strict mode is on, or the app never ran here. The user sets the variable or works in the app |
| `Natamux is not running` | The command runs outside a Natamux terminal and the app is closed. The user opens the app |
| 403 from a command | The token of a task may not do this. A person does it in the app |
| `natamux done` is refused | The stage of this terminal does not run now, for example after it sent the task back. End your turn |
| A check fails again and again | Read the reasons in **Progress > Show evidence**. After two failures the task waits: the user fixes it and clicks **Mark as done**, or **Approve anyway** |
| The task stays idle | The agent ended its turn without `natamux done`. The activity shows its last line (Claude Code, Codex). Type in the terminal, or click **Resume** |
| A Codex stage fails about 3 minutes after its last action | Codex sends no hook for a failed turn, so Natamux reads the error from its session file. The reason says why, such as a plan limit and when it resets. Then type to Codex, or click **Start agent** |
| The task needs input: "Natamux could not type the prompt" | The user has unsent text in the terminal of the agent, or the agent shows a dialog, or Natamux stopped before it could type. The user sends or clears the text, or answers, then clicks **Resume**: the agent gets the prompt |
| **Resume** or **Send back** says "Nothing was sent" | The same reasons. Nothing changed: free the terminal, then click again |
| A stage failed at a plan limit | The user can click **Resume after the reset** on the stage card, when Natamux knows the reset time (Claude Code, Codex). The stage then resumes once by itself. Only a person can plan this, not an agent |
| The task needs input after a restart | The restart cut the turn of the agent. The user clicks **Resume**, and Natamux tells the agent to check its last action and go on. With parallel stages, the user clicks **Resume** on the card of each stage |
| The state does not follow the agent | The agent was started by hand, or its hooks did not load. Use **Start agent**. Check `command -v natamux`. Behind a proxy, add `127.0.0.1` to `NO_PROXY` |
| `command not found` for an agent | Install the agent and log in once, then restart Natamux. Another path: `NATAMUX_CLAUDE_COMMAND` (one variable per agent) |
| "The agent ended right after it started" | Read the terminal: not logged in, a wrong word in the arguments, or a version that is too old |
| A stage stays ready | It waits for a dependency, an open subtask, a free slot (`agents.maxRunningAgents`) or the setup script. The activity list says which; for a slot, the app also shows **Waits for a free agent slot** |
| Automated tests does not start | A stage of the group before it still waits for approval |
| Review sends the task back without end | Set `agents.maxSendBacks`, for example to 2 |
| A subtask does not answer | Run `natamux task show T-0512` once, then tell it what to do with `natamux task tell T-0512 'Go on with step 2.'` |
| Notices do not reach the parent | They wait while its agent works, asks the user, or has unsent text in its prompt. After the user stopped Claude Code with Esc, they wait for the user's next prompt. The activity list says why |
| The workspace cannot be removed | It has uncommitted files. Commit or discard them |
| The workspace stays because the cleanup script failed | The message has the last lines of `.natamux-cleanup`. Remove the workspace again: it goes even if the script fails again |
| "unable to read tree" | The repository lost objects: `git fetch --refetch origin` in the project folder |
| Push or Create PR fails | Check `gh auth status`. In offline mode both are off |
| CI check: no run starts | The CI workflow must run on pushes to `natamux-ci/**` |
| `.natamux.json` has no effect | The file has an error (open **Settings** of the project), or it was changed only in a worktree |
| Port 4317 is taken | The app picks another port, and `natamux` finds it. Only with `NATAMUX_TOKEN` set by hand outside a task: set `NATAMUX_URL` too |
| macOS or Windows blocks the app | https://natamux.dev/docs/help/troubleshooting/ |

Still broken: the user can open an issue at https://github.com/lenhatthanh20/natamux/issues
