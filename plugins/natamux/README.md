# Natamux plugin for Claude Code

A skill that teaches Claude Code to work inside a Natamux task with the `natamux` CLI: read the task, work stage by stage, ask the user, report each stage done, split work into subtasks. Its other pages explain the app: stages, `.natamux.json`, GitHub, the phone page, security, troubleshooting.

You do not need it for tasks: the `natamux` command holds the same pages (`natamux skill`), and the prompt of each stage tells every agent about it. Install the plugin when you want Claude Code to find the skill by itself, also outside a task:

```
/plugin marketplace add lenhatthanh20/natamux
/plugin install natamux@natamux
```

The pages are in `skills/natamux-task/`. `crates/natamux-cli/src/skill_command.rs` builds them into the command. The plugin has the version of the app.
