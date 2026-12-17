# Performance numbers

The speed targets of the native app and the daemon, how CI measures them, and the numbers of each run that changed them. Started by T-0223 (the fixes of the T-0221 report, parts P1 to P9).

- Numbers come from CI runners: macOS (`macos-15`) for the app, Linux (`ubuntu-latest`) for the daemon. A CI display runs at 60 Hz, so "1 refresh" is 16.7 ms there (8.33 ms on the owner's 120 Hz Mac).
- `.github/workflows/perf.yml` runs nightly on `main` (03:17 UTC), by hand (`workflow_dispatch`), and on a push to `natamux-ci/perf` or `natamux-ci/perf-*`.
- `scripts/perf-check.py` takes the median of each number over its runs and writes a table to the job summary.

## Targets

The existing targets are in [plan-rust-migration.md, "Target numbers"](plan-rust-migration.md#target-numbers). The rows below add the targets of the T-0221 report and the CI name of each number.

"Gated": `perf-check.py` fails the run when the median is over the target (`TARGETS` in `scripts/perf-check.py`). A target that no CI run meets yet only shows in the table. Any number with a baseline that is worse than the baseline by more than max(20%, 0.5 ms) shows as `slower than baseline (warning)` and does not fail the run (`scripts/perf-baseline.json`; `null` means no baseline yet): runners differ by up to 2 times, so only a paired run can prove a loss ("Paired runs"). The 0.5 ms floor is only for `_ms` rows: a row of 1 ms may move 0.5 ms before it counts. A row that is gated or in `REQUIRED` and has no value fails the run as "missing"; `REQUIRED` is the rows of `TARGETS`, the rows that existed before T-0438 and every row of "Rows of the owner's scale" below. A flag `_ok` is 1 for true and 0 for false.

| Flow | Measure | CI name | Target | Gated |
|---|---|---|---|---|
| Start | Start to the first frame | `first_frame_ms` | ≤ 300 ms | Yes |
| Start | Start to the dashboard with data | `first_data_ms` | ≤ 1,000 ms | Yes |
| Start | Start to the first frame, `$SHELL` rc sleeps 3 s | `slow_shell_first_frame_ms` | ≤ 300 ms | Yes |
| Start | Start to the dashboard with data, `$SHELL` rc sleeps 3 s | `slow_shell_first_data_ms` | ≤ 1,000 ms | Yes |
| Task switch | Click to a frame with the task's data, task seen in the last 10 switches | `task_switch_seen_p95_ms` | ≤ 1 refresh | No: 22–30 ms on CI (2 frames) |
| Task switch | Click to full data, task not seen before | `task_switch_unseen_p95_ms` | ≤ 300 ms p95 | Yes |
| Live events | A task change in the daemon to the redrawn row | `event_to_row_p95_ms` | ≤ 50 ms p95 | Yes |
| Task list | UI-thread time per dashboard event, 200 tasks, 30 agents | `event_ui_p95_ms` | ≤ 1 ms p95 | No: 0.95–1.02 ms on CI (second round) |
| Diff | Click on a file to its diff drawn | `diff_click_p95_ms` | ≤ 100 ms p95 | Yes |
| Palette | Key to new rows, 1,000 tasks | `palette_key_p95_ms` | ≤ 1 refresh | No: p50 15–26, p95 23–37 ms on CI (second round) |
| Agents grid | Time between frames while the window resizes, 6 panes | `resize_frame_p99_ms` | ≤ 1 refresh p99 | No: 36–44 ms on CI (the runner's virtual GPU); 17–20 ms on the owner's Mac at 120 Hz, see "On the owner's Mac" |
| Board | Frame that draws the board, 300 Done tasks | `board_frame_p95_ms` | ≤ 1 refresh | No: 13–31 ms on CI (second round) |
| Background | App CPU, window in the background, idle | `table_background_cpu_pct` | ≤ 0.5% | Yes, at 1.0% (the CI "after" + 20%) |
| Focused idle | App CPU with focus, nothing moving | `table_focus_cpu_pct` | ≤ 1% | Yes, at 2.5% (the CI "after" + 20%) |
| Background | Draws a second behind Finder | `table_background_draws` | ≤ 0.2 | Yes (also in `motion-cost.sh`) |
| Memory | App RSS after the flows, before the terminal flood | `app_rss_mb` | Draft ≤ 800 MB | Yes |
| Memory | Daemon RSS after 30 shells printed 20 MB each | `daemon_busy_rss_mb` | Draft ≤ 1 GB | Yes |
| Daemon start | `TaskSync::init` with 2,000 task files, cold index | `task_init_2000_ms` | ≤ 300 ms (P4 threshold) | Yes |
| Hooks | `HookService::handle` with 30 agents at once, back to back | `hook_p95_ms` | ≤ 5 ms p95 | No: 18–43 ms on CI. 30 threads with no pause on 4 cores queue on the store lock; a hook's own work is 0.3 ms (`hook_single_p50_ms`). Meeting it needs task file writes outside the one store lock: its own task |
| Hooks | The same with 20 ms between an agent's hooks | `hook_paced_p95_ms` | ≤ 5 ms p95 | No: 5.4–7.2 ms in the runs without a disk stall, 57–157 ms with one |
| Hooks | The same, 30 agents with 20 ms between hooks | `hook_paced_p95_ms` | ≤ 5 ms p95 | No: reported, no baseline yet |
| Terminals | Echo of a quiet shell while 5 flood | `echo_flood_p95_ms` | ≤ 10 ms p95 | Yes (also asserted in `daemon_bench.rs`) |
| Terminals | Echo of a typed shell while 29 agents print | `echo_agents_p95_ms` | ≤ 5 ms p95 | Yes (also asserted in `daemon_bench.rs`) |

## How each number is measured

### App flows: `natamux-app --bench-flows`

`crates/natamux-app/src/app/flow_bench.rs` and `flow_bench_steps.rs`. The flag implies `--fake-daemon`. The fake grows its task list to `--bench-tasks N` (default 200) copies of the seed tasks; the shots never do this, so they keep the seed data. Each flow runs 5 times; the cheap flows (the ones with many tiny runs, such as a key or a hover) run 30 times (`MANY_RUNS`). Every flow first runs one warm-up that is not kept; the warm-up repeats run 0, so a flow that must open another item on run 0 counts its calls itself (`diff_click`, `task_switch`). At the end the app saves a perf report (its `flows` part has every run), prints one `flow_bench: {...}` line with `<flow>_p50_ms`, `<flow>_p95_ms`, `<flow>_max_ms` and `<flow>_runs` of each flow and the other numbers, and quits. A flow that cannot run prints `flow_bench: <flow> skipped: <why>` and the next one runs.

The frame budget (`REFRESH_MS` in the bench) is the display's measured refresh, not a fixed 16.7 ms; the report has a `refresh_ms` field for it. `app_rss_peak_mb` is the highest app memory seen during the run (on Linux also the kernel's `VmHWM`); `app_rss_mb` stays the value before the terminal flood. `--bench-projects P` and `--bench-stages S` size the fake for the owner's-scale flows (P projects, S stages per task with parallel groups); the flows still use fixed sizes (1,500 tasks in 50 projects, 3,000 tasks with 50 or 100 stages), so these two flags have no effect yet. `--bench-tasks N` with `--fake-daemon --count-draws` and no `--bench-flows` grows the fake to N tasks for `scripts/motion-cost.sh` (`TASKS=300` gives the rows `tasks300_*`).

`--bench-only resize` runs that flow alone (it implies `--bench-flows`); `--bench-repeat N` (1 to 100, default 1) repeats the 40 window steps N times. `--bench-only task_switch` runs the task switch alone. The CI step "Task switch with 1,000 tasks" runs it 5 times with `--bench-tasks 1000` into `perf/flows-1000.txt`, which `scripts/perf-check.py` reads. With 1,000 tasks the rows are named `task_switch_seen_1000_*` and `task_switch_unseen_1000_*`, so the rows of the 200-task runs keep their meaning. A run of one flow prints no `tasks` and no `app_rss_mb`. The `resize` flow also prints `resize_frames`, `resize_frame_p95_ms` and `resize_frame_max_ms`. The CI step "Profile of one flows run" runs `--bench-only resize --bench-repeat 15` (about 30 s) under `sample` into `perf/resize-sample.txt`, and its output line goes to `perf/resize-flows.txt`, which `scripts/perf-check.py` does not read.

"Drawn" below means: the end of the first frame whose frame callback sees the change. A frame callback runs before the frame's draw; a task spawned in it runs on the main thread right after that draw.

| CI name | From | To |
|---|---|---|
| `task_switch_seen_*` | `Dashboard::open` of one of two tasks opened in turn (both open before) | drawn, once the workspace has the task's change list |
| `task_switch_unseen_*` | `Dashboard::open` of a task never open before | drawn, once the workspace has the task's change list |
| `event_to_row_*` | the fake sends a task list with a new title of the first task | drawn, once the dashboard has the new title |
| `event_ui_*` | each `Dashboard::apply` in `Dashboard::watch`, while 30 fake agents send 60 Activity, Usage, DiffStats, Terminals and task-list events a second for 10 s | the end of that update, so the observers it wakes are in it |
| `event_draws_per_event` | the window's draws in the agents' 10 s, less the draws of 2 quiet seconds before | divided by the events |
| `diff_click_*` | a file picked in the Changes tab (another file each run) | the next frame drawn |
| `editor_type_5000_*` | each of 20 keys typed in a 5,000-line TypeScript file in the editor tab (cursor at its start) | the first frame drawn after the key |
| `diff_open_10000_*` | a 10,000-line diff (about 140 hunks) picked in the Changes tab, after another file (the fake answers at once) | the first frame that draws it |
| `resize_frame_p50_ms`, `resize_frame_p99_ms` | perf overlay frame times while the window steps 40 times between 1280×800 and 1100×700, 6 panes in the Agents grid | |
| `palette_key_*` | the jump palette's query grows by one letter, 1,000 tasks | the next frame drawn |
| `task_switch_seen_1000_draw_*` | the same flow with 1,000 tasks (`--bench-only task_switch --bench-tasks 1000`) | start of the frame that shows the change, to the end of its draw |
| `resize_full_frame_p50_ms`, `resize_full_frame_p99_ms` | the same steps with a full history (`scrollback_lines(120)` lines of 120 columns) in each of the 6 panes, which are terminals never open before. `resize_frame_*` stays the control with empty screens | |
| `board_select_frame_*` | the Down key sent to the focused board with Show finished, through the keymap, so the selection moves one card | frame start to the end of its draw (main-thread time) |
| `editor_type_5000_draw_*`, `editor_type_50000_*`, `editor_type_50000_draw_*` | as `editor_type_5000_*`, and the same in a 50,000-line file (about 3 MB); `_draw_` starts at the frame start | `_draw_`: the end of the frame's draw |
| `diff_open_10000_draw_*` | start of the frame that draws the 10,000-line diff | the end of its draw |
| `changes_pick_2000_draw_*` | a far-away file picked in a Changes tab with 2,000 changed files | start of the first frame that shows the diff, to the end of its draw |
| `file_tree_5000_frame_*` | the Files panel with 5,000 files in 50 open folders told to draw again, 20 times | frame start to the end of its draw |
| `diff_update_10000_main_ms` | the fake rewrites one line of the shown 10,000-line file and sends `WorkspaceChanged`, as the daemon does; 5 runs | the heaviest frame within 1 s (frame start to the end of its draw), median of the runs. The diff and the rows of a large file are worked out on a background thread; the draw that shows them puts them into the sides, so this is main-thread time, not only the update call |
| `<flow>_draw_p50_ms`, `<flow>_draw_p95_ms` (`task_switch_seen`, `task_switch_unseen`, `diff_click`, `palette_key`) | start of the frame that shows the change | end of its draw: the frame alone, without the wait for the display's next refresh |
| `board_frame_*` | the board with Show finished, 300 Done tasks and the 200 open tasks of the event flows, told to draw again | frame start to the end of its draw (main-thread time) |
| `app_rss_mb` | `ps` RSS of the app after the flows, before the terminal flood | |
| `app_rss_peak_mb` | the highest RSS read during the flows and at the end | |

Terminal flows and gate 2 (`terminal_*`, `term_*`, `gate2_*`):

- Key to glyph (`terminal_key_to_glyph_p95_ms`, `terminal_key_flood_to_glyph_p95_ms`, `gate2_key_to_glyph_p95_ms`): the key is sent, and the time ends at the end of the draw of the first frame whose draw holds the echo. A frame that starts before the echo was parsed does not count; the next one does. It is the end of the app's draw, not the GPU present or the display's refresh, which the app cannot see. So it no longer holds one more refresh, and the numbers before T-0396 (about 34 ms) are not the same measure. These rows have no baseline in `scripts/perf-baseline.json`, so nothing needs a reset.
- `term_flood_draw_*`: every frame drawn while one pane prints 100 lines a second for 4 s, frame start to the end of its draw. `term_grid_draw_*`: the same with all 6 panes of the grid printing 10 lines a second each for 4 s.
- `term_find_stall_max_ms`: the longest gap between two frame ends while the find scans and in the 500 ms after. A pane holds at most `TERMINAL_HISTORY_BYTES / 24` cells (about 3,500 rows of 120 columns), so the flow scans the largest history a pane can hold; the matches go to `term_find_matches`. `term_parse_app_mb_s` counts MiB a second. `term_wide_cols` and `term_wide_rows` are the size of the wide pane.
- The cell frame (B-T1) finds the rows to draw again by a per-row compare of the cells (a row cache keyed by the row's cells and the flag of the cell before), not by alacritty's `term.damage()`.
- The draw causes: `--count-draws` also prints a `draw-causes` line on stderr each second: wakes of the motion timer (`beat`, `spin`, `pulse`), the views they notified, and `other`, the draws that no wake explains. Stdout is as before.

Known limits of the flow timers:

- Task switch: the git banner and the details panel have no state a bench can read, so only the change list counts.
- Diff: the diff view has no state a bench can read. The fake answers the read at once, so the next frame has the diff.
- The fake answers every read at once: the flows time the app, not git or the daemon.

### Start: `natamux-app --smoke`

`--smoke` prints `smoke: first_frame_ms=… first_data_ms=…` and the start steps before the first frame: `log_trim_ms`, `fonts_ms`, `view_state_ms`, `themes_ms`, `keymap_ms`, `menus_ms`, `window_open_ms`, then `first_draw_ms` (the end of the start code to the first frame) and `app_rss_smoke_mb`. It waits up to 5 s for the task list before it prints (`none` when it never came). Every perf report has the same numbers under `start`.

Where the start is gated (a change from the spec, which put the gate in the `app-macos` smoke):

- `perf.yml` gates the median of 5 starts: `first_frame_ms` ≤ 300 and `first_data_ms` ≤ 1,000 (`scripts/perf-check.py`). One start right after a build is too noisy for a gate: a cold start on CI took 1,550 ms, 258 ms of it for the fonts, while the 5 starts of `perf.yml` took 185–285 ms.
- `perf.yml`, "Start with a slow login shell": 5 starts with a `$SHELL` whose rc sleeps 3 s, as `slow_shell_first_frame_ms`, gated at 300 ms on their median. First run ([40774201791](https://github.com/lenhatthanh20/natamux/actions/runs/40774201791)): 225–381 ms, median 270.5, against 162 ms for a plain start in the same run. The window does not wait for the shell, but a start next to it is about 100 ms slower; not looked into yet.
- `rust.yml` `app-macos`, "Smoke test, slow login shell": the same with 3 starts on every app change, failing over 1,000 ms. Right after the build that runner is slow (one run: 205, 333 and 377 ms, with the first data at 3.1–3.5 s), so this limit only catches a window that waits for the 3 s shell or the daemon.
- The `--smoke` run itself only prints its numbers.

### Idle cost: `scripts/motion-cost.sh`

CPU and draws a second of the fake's task table with focus and behind Finder; it prints a `motion_cost: table_…` line. With `PROFILE=1`, macOS `sample` profiles the app for 10 s after the focused phase, still with focus, into `PROFILE_FOCUS_FILE`, and for 10 s after the background phase, still in the background, into `PROFILE_FILE`; perf.yml uploads both in the `perf-app` artifact. The CPU numbers do not include the sampling.

### Daemon: `tests/daemon_bench.rs`

`NATAMUX_BENCH=1 cargo test --release --locked -p natamux-daemon --test daemon_bench -- --nocapture`. The new numbers are in `tests/daemon_bench_parts/loads.rs`. With `NATAMUX_BENCH_JSON=path` the numbers are also written as JSON.

| CI name | What |
|---|---|
| `daemon_busy_rss_mb` | RSS of the test process after 30 shells each printed 20 MB from 30 threads at once. It runs before the restored-screens bench (`opens`), so the memory that bench frees does not stay in the RSS. |
| `task_init_500_ms`, `task_init_2000_ms` | `TaskSync::init` with 500 and 2,000 task files and a new index: every file is read |
| `task_init_500_warm_ms`, `task_init_2000_warm_ms` | the same files again with the index of the first load, as at a daemon start with no change |
| `hook_p50_ms`, `hook_p95_ms` | `HookService::handle` from 30 threads at once, 40 Claude Code hooks each (prompt, tool start, tool end, turn end), the task found by the working directory |
| `hook_single_p50_ms`, `hook_single_p95_ms` | the same hooks from one thread, one agent after the other: the work of a hook, with no queue |
| `hook_paced_p50_ms`, `hook_paced_p95_ms` | the same from 30 threads, each starting 0.7 ms after the one before and waiting 20 ms after each hook (50 hooks a second each, far more than a real agent): what an agent waits for a hook. `hook_p95_ms` adds the queue of 30 busy threads on 4 cores, which no real use has |
| `restore_snapshot_ms` | p50 of 10 runs: from `attach` to the first snapshot bytes the client gets, for a shell with a saved screen (120x40, 1,000 history rows) that the open-shells file lists. Asserted at 50 ms in `daemon_bench.rs`; the numbers are in `tests/daemon_bench_parts/opens.rs`. |
| `screen_save_30_ms` | `TerminalService::save_screens` with 30 shells that each hold a full screen and printed since: the cost at shutdown. Reported; asserted at 1,000 ms in `daemon_bench.rs`. |
| `hook_folder_scan_stall_max_ms` | the slowest hook while 30 agents send paced hooks (350 each, about 7 s) and `TaskService::init` has started the folder scan over 2,000 task files: a hook that waits for the scan. Reported only. |
| `changes_list_ms` | p50 of 6 runs of `list_changes` with counts, in a repo of 20,000 tracked files with 300 edited and 300 untracked ones; the first run is dropped as a warm-up. Reported only. |
| `echo_split_p95_ms` | as the echo bench with 5 flooding shells, but the typed shell writes `k`, waits 1 ms and writes `j`; the time is from the input to the chunk that brings the echo to 2 bytes. Reported only. |
| `shell_first_output_ms` | p50 of 5 runs: from the real `spawn_shell` of the login shell in a temp folder to its first output byte. It depends on the shell and its startup files, so it is only reported. `null` when the spawn fails or on Windows. |

### Rows of the owner's scale (T-0438)

Every row below is in `REPORTED` of `scripts/perf-check.py`, and in `REQUIRED` too unless the list says it is not built yet (`NOT_BUILT` in the script: a row that no bench emits must not fail the run). Times are in ms; a row ending `_us` is in microseconds, `_kib` in KiB, `_mb` in MiB. The sizes are those of the spec's "owner's scale": 300 terminals, 100,000 tracked files with 13 worktrees, 50 projects x 30 tasks (1,500) or a 3,000-task list, 100 stages with 30 in parallel, 20,000 changed files, a 100,000-line diff (1 MB a side). A row whose size cannot run in a run reports the largest size that runs, and the doc of the run says so.

How a run is repeated (`perf.yml`): the daemon bench (one `daemon-<n>.json` a run), the terminal bench, gate 2 (30 terminals, then 300) and `scripts/motion-cost.sh` (table, 300 tasks, one task open) run 5 times, so a median is a median. Only the first motion run is profiled. A `flow_bench: <flow> skipped:` line on stderr fails the flows steps; the stderr of every bench step is kept in the artifact. Each job writes `perf/runner-info.txt`: `runner_info: cores=… display_hz=… os_build=…` (`display_hz` is 0 when macOS reports none), so two runs on different runners are not compared.

Bench sizes can be changed with environment variables (the CI defaults are in brackets): `NATAMUX_BENCH_SHELLS` (300), `NATAMUX_BENCH_TRACKED` (100000), `NATAMUX_BENCH_CHANGED` (20000), `NATAMUX_BENCH_COMMITS` (200000), `NATAMUX_BENCH_REFS` (5000), `NATAMUX_BIG_FILES` (100000), `NATAMUX_BIG_WORKTREES` (13), `NATAMUX_BENCH_BUSY_MB` (4) and `NATAMUX_BENCH_PARSE_MB` (96). The `shells_used_*` rows give the size a run really used (cut to `MAX_SESSIONS`), and the `*_matches` rows are informational. `terminal_bench` times 5 parses for each parse row. The unit test `workspaces/symbols/big_tests.rs` writes its `index_*` rows to `NATAMUX_INDEX_JSON` when `NATAMUX_BENCH=1` is set (100,000 files, 13 worktrees); the "Index bench" step of `perf.yml` keeps them in `perf/daemon-index.json`. The daemon-bench job needs about 1 GB of disk for the 100,000-file repository and 12 more index worktrees; lower `NATAMUX_BIG_WORKTREES` when it is too slow.

Terminals, daemon (`daemon_bench` and `terminal_bench`; real PTY shells where the name says open, spawn or close, fake PTYs for the rest):

| CI name | What it times |
|---|---|
| `shells_open_100_ms`, `shells_open_300_ms` | 100 and 300 real shells started one after the other, until the last one has printed its first byte |
| `shell_spawn_p95_ms` | p95 of one `spawn_shell` to its first byte, while the daemon already holds busy shells |
| `daemon_idle_300_rss_mb`, `daemon_busy_300_rss_mb` | RSS of the daemon with 300 open shells, idle, and after each printed 20 MB |
| `daemon_fds_300` | open file descriptors of the daemon with 300 shells |
| `close_all_64_ms`, `close_all_300_ms` | 64 and 300 shells closed at once, to the last one gone from the list |
| `parse_scaling_8_mb_s`, `parse_scaling_64_mb_s`, `parse_scaling_300_mb_s` | output parsed a second, summed over 8, 64 and 300 shells that all print at once; higher is better |
| `timer_latency_300_p99_ms` | p99 of how late the daemon's scheduler thread runs a timed job with 300 shells open |
| `echo_flood_300_p95_us` | p95 of one typed key to its echo, in a shell among 300 where the others flood; the key goes through `service.input` |
| `echo_while_attach_burst_p95_us` | the same echo while many clients attach to other shells at once |
| `reattach_idle_100_ms` | 100 idle shells attached again, to the last snapshot byte |
| `daemon_cpu_300_unwatched_pct` | CPU of the daemon over 10 s with 300 shells that print and have no client |
| `screen_resize_full_history_ms` | a width change of a shell with a full history (`terminal_bench`) |
| `parse_small_writes_mb_s` | parse speed with many small writes, as a shell prints; compare `parse_plain_mb_s`; higher is better |
| `daemon_ring_shell_mb` | RSS a shell holds for its output ring and screen (history included), after it printed and nobody watched |
| `echo_flood_p95_ms`, `echo_agents_p95_ms`, `echo_split_p95_ms` | the existing echo rows, now with 1,000 echoes and 3 decimals |

Terminals, app:

| CI name | What it times |
|---|---|
| `term_tui_spinner_draw_p95_ms` | 6 full-screen TUI panes, one status row changes 20 times a second: frame start to the end of its draw |
| `term_wide_draw_p95_ms` | the same in a 240x70 pane |
| `term_scroll_draw_p95_ms` | frames while a pane scrolls through its history |
| `term_find_stall_max_ms` | the longest gap between two frame ends while a find runs over the largest history a pane holds, and 500 ms after |
| `term_select_draw_p95_ms` | frames while a drag selection grows over the pane |
| `agents_grid_event_draw_ms`, `agents_grid_draws_per_event` | the cost of a task event, in a grid, for a task the grid does not show (1,000 tasks): the draw time and the draws divided by the events |
| `term_parse_app_mb_s` | output the app's terminal parses a second; higher is better |
| `gate2_300_*` | the rows of gate 2 (`key_to_glyph_p95_ms`, `key_to_echo_p95_ms`, `hidden_draws_per_s`, `hidden_cpu_pct`, `show_latency_p95_ms`, `panes_frame_p99_ms`), with 300 terminals; `scripts/gate2-ci.sh bin 300` calls `gate2-numbers.py --prefix gate2_300_` |

Diff and Changes (`changes_*`, `file_diff_*`, `graph_read_ms` in the daemon bench; the draw rows in the app flows):

| CI name | What it times |
|---|---|
| `changes_list_100k_ms`, `changes_list_20000_ms` | `list_changes` with counts: 100,000 tracked files (5,000 edited, 2,000 untracked), and 20,000 changed files. `changes_fresh_20000_ms` is an extra row |
| `changes_get_20000_ms` | `GET` of the change list with 20,000 files, through the service |
| `file_diff_20000_ms`, `file_diff_repeat_ms` | `file_diff` of one file with 20,000 changes, and the same file read again at once |
| `changes_pick_20000_draw_p50_ms`, `_p95_ms` | a file picked in a Changes tab with 20,000 files (list and tree): frame start to the end of its draw |
| `changes_caret_20000_draw_ms` | the draw after a caret move in the diff with 20,000 files in the list |
| `changes_update_20000_main_ms` | the heaviest main-thread frame within 1 s after a `WorkspaceChanged` with 20,000 files |
| `diff_open_100000_ms`, `diff_open_100000_draw_p50_ms`, `_p95_ms` | a 100,000-line diff (20,000 hunks of unequal size; a deletion-heavy case too) picked, to the first frame, and that frame's draw |
| `diff_scroll_100000_frame_p95_ms`, `diff_hover_100000_frame_p95_ms` | frames while the 100,000-line diff scrolls, and while the pointer moves over its hunks |
| `diff_update_100000_main_ms` | as `diff_update_10000_main_ms` for the 100,000-line diff |
| `graph_read_ms` | the History graph read with 5,000 refs and 200,000 commits |

Editor, search and index:

| CI name | What it times |
|---|---|
| `index_build_100k_ms`, `index_build_100k_ok`, `index_build_peak_rss_mb` | the first index build of a 100,000-file worktree; `_ok` is 1 when it ended, and the growth of the daemon's RSS after the build |
| `index_open_from_disk_ms` | the index file of that worktree opened at a daemon start |
| `index_refresh_13x100k_ms` | a refresh of 13 worktrees of 100,000 files with one file touched |
| `index_definitions_p95_us`, `index_search_p95_us` | p95 of Go to Definition and of Go to Symbol in Workspace answers, over many queries |
| `index_usages_p95_us` | p95 of a usages answer for a name with 1,000 matches in the 100,000-file repository |
| `index_all_start_ms` | the call time of `index_all` with 40 projects and 400 tasks: how long the daemon waits before it listens |
| `index_build_echo_p95_us` | the echo of a typed key while an index build runs |
| `find_in_files_100k_ms` | Find in Files over 100,000 files: a literal with 10 matches and a regex with 10,000 (the worse of the two); `find_in_files_regex_100k_ms` is the regex alone |
| `file_names_100k_ms` | the file name list of a 100,000-file worktree |
| `go_to_file_key_100k_p95_ms` | one key typed in Go to File over 100,000 names, to the end of the draw of its rows |
| `file_tree_refresh_50x5000_ms` | the Files tab with 50 open folders of 5,000 files, after a workspace change |
| `editor_jump_1mb_ms`, `editor_hover_50000_ms`, `editor_find_type_1mb_ms`, `editor_hold_key_50000_frame_p95_ms` | Go to Definition in a 1 MB file; a mouse move in a 50,000-line file; a key typed in editor find over 1 MB; frames while a key is held in a 50,000-line file (a key slower than its 33 ms gap counts from the key to the end of its frame) |

Worktrees and tasks (the daemon bench; one generated repository with a local bare origin):

| CI name | What it times |
|---|---|
| `create_100k_ms`, `create_100k_fetch_ms`, `create_100k_checkout_ms` | a task worktree created in a 100,000-file repository, in total and the fetch and checkout steps as the service logs them (whole ms; it has no setup step) |
| `create_burst_20_ms`, `create_spawns` | 20 creates at once on one repository; git processes started by one create |
| `task_delete_100k_ms`, `delete_spawns` | a task with a 100,000-file worktree deleted, to the answer; git processes started by one delete |
| `task_create_5000_ms`, `task_delete_5000_ms` | a task created and deleted while the store holds 5,000 tasks |
| `diff_stats_300_cold_ms`, `diff_stats_300_expiry_spawns` | diff stats of 300 tasks read cold; git processes started in the 10 s after their 5-minute age ends (the clock of the service is moved, one read a second) |
| `repos_list_40_ms` | `GET /repos` with 40 projects |
| `git_call_overhead_us` | one git call of the daemon, less a bare `git` spawn |

Data and app shell:

| CI name | What it times |
|---|---|
| `task_switch_seen_3000x50_draw_p50_ms` | as `task_switch_seen_*_draw_*` with 3,000 tasks in 50 projects |
| `tree_build_3000x50_ms` | `TreeModel::build` with 3,000 tasks in 50 projects |
| `event_ui_3000_p95_us` | each `Dashboard::apply` of a task event with 3,000 tasks, as `event_ui_*` |
| `list_event_3000_ms` | one task list event with 3,000 tasks, to the end of its update |
| `sidebar_key_move_3000_ms` | one Down key in the sidebar with 3,000 tasks, frame start to the end of its draw |
| `progress_frame_3000x50_ms` | one frame of the Progress layout with 3,000 tasks in 50 projects |
| `details_progress_100stages_frame_ms`, `progress_pulse_100_draw_p95_ms` | a frame of the details Progress tab with 100 stages (30 running); the draw of one pulse tick |
| `first_data_3000_ms`, `start_300_agents_ms` | start to the dashboard with a 3,000-task list; the start of 300 agents, to the last one shown running |
| `hook_staged_50stages_p95_us`, `hook_cwd_lookup_5000_p95_us` | a staged hook with a 50-stage pipeline; the task found from a working directory among 5,000 tasks |
| `apply_event_alloc_kib`, `event_fanout_kib_per_s` | KiB allocated by one task event in the daemon; KiB a second sent to clients with 300 agents |
| `task_list_get_5000_ms`, `start_agent_5000_ms` | `GET` of 5,000 tasks; the dependency check of a stage start (`TaskService::blockers`, p50) with 5,000 tasks, not the whole runner |
| `pr_watch_burst_processes` | processes (fake gh calls plus git spawns) the PR watcher starts when 300 agents finish at once |
| `usage_read_100mb_ms` | the usage reader over 100 MB of transcripts |

Feel and size:

| CI name | What it times |
|---|---|
| `click_task_row_1500_draw_p95_ms`, `hover_diff_hunk_draw_p95_ms` | a click on a sidebar row with 1,500 tasks, and a pointer move over a diff hunk; both as real platform input events, to the end of the draw |
| `anim_running_30_draw_p95_ms`, `scroll_sidebar_1500_frame_p95_ms` | frames with at least 30 running tasks animating (300 after `start_300_agents`); `hover_diff_hunk` needs the diff that `diff_open` shows; frames while the sidebar with 1,500 tasks scrolls |
| `blur_sidebar_600_frame_p95_ms` | frames of a blurred sidebar with 600 rows |
| `focus_gain_draw_ms`, `menu_open_200_draw_ms`, `reconnect_grid_6_draws` | the frame after the window becomes active again with 6 panes shown (`motion::set_active` false then true, no real focus move); the frame that first draws a context menu of 200 rows; the window's draws in 1 s while the 6 panes of the Agents grid show the strip after a link drop (the fake sends `Reconnecting`, so the strip reads "Reconnecting") |
| `bundle_mb`, `dmg_mb` | `Natamux.app` and `Natamux-mac-arm64.dmg`, made by `scripts/package-rust-desktop.sh` from the stripped binaries (the "Package sizes" step of `perf.yml`) |
| `linux_targz_mb`, `appimage_mb` | the Linux `tar.gz` and AppImage, made by the same script (job `packages-linux`) |
| `windows_installer_mb` | `Natamux-win-x64.exe` from `scripts/natamux-windows.nsi` (job `packages-windows`, release debug and strip settings) |
| `syntax_grammars_mb` | the size of the tree-sitter grammar symbols in the daemon binary, an estimate from `nm`: Rust symbols of the `tree_sitter_*` crates plus the C parse tables and lexers found by their `ts_` names |
| `app_crate_<crate>_mb`, `daemon_crate_<crate>_mb` | the 15 largest crates of the app and the daemon: `nm -S -C` of the unstripped Linux build, summed by the first path word of each symbol (`scripts/crate-sizes.py`). A generic built in the app counts for the crate it is named from, so it is an estimate. Not required: the names change with the code |

Extra rows of the flows, shown and never gated: `diff_open_100000_del_ms` and `diff_open_100000_del_draw_p50/p95_ms` (the deletion-heavy diff), `changes_pick_20000_tree_draw_p50/p95_ms` (the folder tree), `go_to_file_key_100k_draw_p50/p95_ms`, `sidebar_key_move_3000_draw_p50/p95_ms`, `editor_jump_1mb_draw_*`, `editor_find_type_1mb_draw_*`, `task_switch_unseen_3000x50_draw_*`, `term_wide_cols`, `term_wide_rows`, `term_find_matches`. `editor_hover_50000_ms` is the pointer move plus the frame it draws, or the move alone when no frame follows within 100 ms. Every flow also has `<flow>_max_ms`. The daemon rows `shells_used_*`, `find_in_files_regex_100k_ms`, `changes_fresh_20000_ms`, `index_files`, `index_worktrees`, `index_refresh_ok` and `index_store_mb` are extras too.

Package formats: the macOS dmg is `ULMO` (lzma) and the Windows installer `SetCompressor /SOLID lzma`; the Linux `tar.gz` stays, as `natamux-update` reads it (see `release-process.md`).

## Before and after (CI)

Two `perf.yml` runs each, as "run 1 / run 2". Before: P1 alone on `main` ([40743258182](https://github.com/lenhatthanh20/natamux/actions/runs/40743258182), [40758669552](https://github.com/lenhatthanh20/natamux/actions/runs/40758669552)). After: all parts of T-0223 ([40758700738](https://github.com/lenhatthanh20/natamux/actions/runs/40758700738), [40761696459](https://github.com/lenhatthanh20/natamux/actions/runs/40761696459)). macOS 15 runner at 60 Hz, 200 fake tasks; daemon numbers on Linux. A "–" is a run whose bench measured that flow another way (the board and palette flows were changed after the first run, so their first numbers do not compare).

| CI name | Before | After |
|---|---|---|
| `first_frame_ms` | 592 / 733 | 185 / 201 |
| `first_data_ms` | 643 / 754 | 243 / 272 |
| `fonts_ms`, `themes_ms` (`log_trim_ms`, `view_state_ms` ≤ 0.1) | 14.3, 6.0 / 17.7, 10.5 | 15.2, 6.9 / 17.9, 9.4 |
| `task_switch_seen_p95_ms` | 23.5 / 27.7 | 29.2 / 27.9 |
| `task_switch_unseen_p95_ms` | 20.9 / 25.3 | 26.9 / 30.0 |
| `event_to_row_p95_ms` | 26.7 / 34.5 | 35.0 / 33.7 |
| `event_ui_p50_ms` | 0.86 / 0.85 | 0.05 / 0.05 |
| `event_ui_p95_ms` | 2.50 / 2.50 | 1.69 / 1.45 |
| `event_draws_per_event` | 0.90 / 0.90 | 0.86 / 0.87 |
| `diff_click_p95_ms` | 28.4 / 23.8 | 26.2 / 39.0 |
| `palette_key_p95_ms` | 42.1 / – | – / 46.2 |
| `resize_frame_p99_ms` | 38.2 / 38.4 | 37.1 / 42.4 |
| `board_frame_p95_ms` (300 Done + 200 open) | – / 113.3 | 71.5 / 88.3 |
| `app_rss_mb` | 282 / 339 | 289 / 191 |
| `table_focus_cpu_pct`, `table_background_cpu_pct` | 1.8, 0.6 / 2.3, 0.7 | 2.1, 0.8 / 2.2, 0.5 |
| `daemon_busy_rss_mb` | 725 / 714 | 719 / 717 |
| `task_init_500_ms`, `task_init_2000_ms` (cold) | 35 / 53, 141 / 216 | 53 / 59, 214 / 241 |
| `hook_p50_ms`, `hook_p95_ms` | 0.28 / 0.37, 13.4 / 38.1 | 4.5 / 4.2, 14.9 / 16.5 |
| `serialize_full_ms` (full snapshot, 120 cols) | 5.1 / 7.0 | 6.7 / 7.4 |
| `snapshot_80_full_kib` / `snapshot_80_catch_up_kib`, `serialize_80_full_ms` / `serialize_80_catch_up_ms` | a catch-up sent the full snapshot | 673.3 / 87.9 KiB, 6.3 / 0.6 ms ([40769449712](https://github.com/lenhatthanh20/natamux/actions/runs/40769449712)): 7.7× smaller, 10× faster |

What the numbers say:

- Start (P4): the window no longer waits for the daemon. The first frame came 3–4× sooner, the first data 2.5× sooner.
- Live events (P2, P3): the median UI-thread time per event fell from 0.85 ms to 0.05 ms. The p95 is the task changes (1 event in 10), still over 1 ms: each one sorts and filters the task list and builds the sidebar tree again.
- Board (P2): the cached board and the 50-card cap took a third off. The 200 open cards were the rest; the second round drew them with a list per column (see below).
- Hooks (P7): with a lock per task, the 30 agents of the bench no longer take turns, so all 30 threads run at once on the 4-core runner: the median rose and the p95 stayed in the noise of the "before" runs (13–38 ms). The bench's hooks change no task file (no stage), so a background file writer would not change this number; it was not built. The lock per task matters when one task's stage lookup is slow: the other tasks' hooks no longer wait for it (`hook_service_tests.rs`).
- Catch-up snapshots (P8): a catch-up sends at most 1,000 history rows of the 5,208 at 80 cols. `daemon_bench.rs` reports both snapshots at 80 cols (`snapshot_80_*_kib`, `serialize_80_*_ms`) and fails when the catch-up is not at least 5 times smaller. The change in behavior: the app builds a new screen from each catch-up, so a terminal that fell behind (a flooding agent, a parked terminal over 512 KiB behind, a reconnect out of the ring) keeps only those 1,000 rows above its screen. A first attach still gets the full history.
  - Reverted in T-0403 (2026-12-04): the lost history was the larger cost, so every catch-up is the full snapshot again (the "full" numbers above: 673 KiB and 6.3 ms at 80 cols). The short snapshot is now only the screen the daemon saves to disk for a restart; the bench still reports both.
- Idle (P9): the bench runs on the fake daemon, which has neither the daemon watcher nor the fallback poll, so these numbers cannot show P9. The idle profile (`motion-sample.txt`) shows only waits, no Natamux code.
- Noise: the same code moved 10–50% between runs (`task_init_2000_ms` 141 and 216 before). Only stable numbers have a baseline.

## Second round: high speed app (2026-11-11)

Before: the nightly on `main` ([42806761338](https://github.com/lenhatthanh20/natamux/actions/runs/42806761338)). After: three snapshot runs of `natamux-ci/perf` ([42960131615](https://github.com/lenhatthanh20/natamux/actions/runs/42960131615), [42961472518](https://github.com/lenhatthanh20/natamux/actions/runs/42961472518), [42963673371](https://github.com/lenhatthanh20/natamux/actions/runs/42963673371)), as "run 1 / run 2 / run 3". macOS 15 runner at 60 Hz.

| CI name | Before | After |
|---|---|---|
| `board_frame_p95_ms` | 62.1 | 13.8 / 13.3 / 31.4 (p50 8.9 / 8.2 / 8.2) |
| `palette_key_p50_ms`, `palette_key_p95_ms` | 45.2, 54.5 | 26.3, 36.6 / 18.2, 35.0 / 14.9, 22.9 |
| `event_ui_p95_ms` | 1.28 | 0.95 / 1.02 / 0.99 |
| `task_init_2000_warm_ms` | 57–205 (six nightly runs) | 41.9 / 54.1 / 98.4 |
| `daemon_busy_rss_mb` | 1,212 | 720 / 708 / 717 |
| `app_rss_mb` | 193 | 167 / 163 / 160 |
| `task_switch_seen_p95_ms` | 29.7 | 32.7 / 25.5 / 25.8 |
| `resize_frame_p99_ms` | 36.4 | 39.8 / 38.0 / 39.6 (not changed) |
| `hook_p95_ms` | 23.7 | 16.1 / 17.6 / 17.8 (not changed; noise) |

What was done:

- Board: each column is a gpui `list`, so only the cards on screen are built, not every card of every column (`tasks/task_board_columns.rs`).
- Jump palette: tasks are scored borrowed and only the rows shown are cloned. The fuzzy matcher rejects a non-match before it allocates. The rows are a gpui `list`, so only the rows on screen are built (`palette/task_match.rs`, `palette/palette_list.rs`). The visible-rows list is in runs 2 and 3 only, which is why run 1 is slower.
- Task list events: `TaskView::refresh` filters and sorts borrowed tasks and clones each shown task once (was twice). The notifier no longer clones the task and project lists. The sidebar counts subtasks once per build (was a scan of all tasks per task). The sidebar tree is drawn as a cached view, so a redraw of the sidebar around it does not build it again.
- Details panel: the Progress tab works its progress out once per data change, not on each 125 ms tick of the running stage's pulse.
- Daemon start: `TaskSync::init` does not rewrite the SQLite index when no task file changed.
- Daemon start: the login-shell PATH no longer blocks the daemon from binding its port (see Follow-ups).
- Usage: the transcript readers stream the file line by line and parse only the lines that can hold usage. Before, every line was parsed and all were kept in memory, at each turn end.
- Screen files: a shell that keeps printing is saved at most once every 30 s (was 5 s), and once when its task goes quiet. The save at shutdown is as before.
- History budget: a terminal now holds a true 10 MB, not about 15 MB (the daemon and the app each keep one screen per shell). The cost is less scrollback: 5,208 rows at 80 cols (was 7,812), 3,472 at 120 (was 5,208).
- Terminal socket: `TCP_NODELAY` on the daemon's connections and on the app's terminal socket, so small frames (keys, short output) are not held by Nagle's algorithm. No bench shows this: the daemon bench does not use a real socket.

Notes on the numbers:

- `daemon_busy_rss_mb` 1,212 MB was a bench artifact, not the daemon. The restored-screens bench (`opens`) ran before it, and its freed memory stayed in the process RSS. The busy-shells measure now runs before it.
- Flow bench change: `drawn_when` no longer calls `window.refresh()` before it waits for the frame. That call drew every view again, also the cached ones, so every flow timed a full window draw (with 1,000 tasks for the palette). Numbers of the flows from 2026-11-11 on do not compare with earlier ones. Part of the board and palette gain is this change.
- Noise: the start numbers moved with the runner, not the code. In the slow runs the font load (`fonts_ms`, not touched) took 27–48 ms against 15–24 ms, and `first_frame_ms` / `fonts_ms` stayed about 10.5. One run had `first_frame_ms` 697. So `first_frame_ms`, `first_data_ms` and `slow_shell_first_frame_ms` failed their gate in three of the snapshot runs without a start change.
- `task_switch_seen_p95_ms`, `resize_frame_p99_ms` and `hook_p95_ms` were not changed; their moves are noise.
- Resize frames (`resize_frame_*`) are the gaps between frames from the perf overlay. So p50 16.7 ms is the display's refresh, not work. On the owner's Mac the resize is fine (numbers in "Numbers of 2026-11-11" above). The p95 29–34 ms and p99 36–44 ms here come from the CI virtual machine, which misses about 5% of refreshes while the window size changes.
- Run [42972562275](https://github.com/lenhatthanh20/natamux/actions/runs/42972562275): no gated number failed. `board_frame_p95_ms` 13.5, `event_ui_p95_ms` 0.91, `palette_key_draw` p50 / p95 6.2 / 11.1 ms. Start: `first_frame_ms` 191.5, `first_data_ms` 275.9, `slow_shell_first_frame_ms` 260.5, `fonts_ms` 18.7.
- Frame alone (`<flow>_draw_*`): these numbers start at the frame that shows the change, not at the action. The older `<flow>_*` numbers start at the action, so they also hold the wait for the display's next refresh: 0 to 16.7 ms at 60 Hz. So a "≤ 1 refresh" target on the older number cannot hold at p95. Read the `_draw` number against 1 refresh.
- Flow timings vary by run: one run after the hook change (run [42966055436](https://github.com/lenhatthanh20/natamux/actions/runs/42966055436)) was slow in every flow (`board_frame_p50_ms` 17.6, `event_ui_p95_ms` 2.45) with no app change. The next run of the same app code was back (`board_frame_p95_ms` 13.6, `event_ui_p95_ms` 1.06). Read a flow number over several runs.
- Run [42967148881](https://github.com/lenhatthanh20/natamux/actions/runs/42967148881) (a slow runner, `fonts_ms` 28.3). Same run: `board_frame_p95_ms` 13.6, `event_ui_p95_ms` 1.06, `hook_p50_ms` / `hook_p95_ms` 3.97 / 12.74. Flow times in ms, p50 / p95:

| Flow | Whole (action to drawn) | Frame alone (`_draw`) |
|---|---|---|
| `palette_key` | 17.9 / 27.9 | 6.9 / 16.0 |
| `task_switch_seen` | 21.3 / 29.3 | 12.4 / 16.9 |
| `task_switch_unseen` | 16.8 / 29.3 | 6.7 / 11.6 |
| `diff_click` | 18.9 / 31.6 | 9.1 / 12.9 |

## Third round: the big performance audit (2026-11-19)

T-0344 read the whole Rust source for cost (160 findings) and fixed the confirmed ones that keep pixels, dependencies and the gpui fork as they are, in two rounds. Before: `main` at c0ca30ce on `natamux-ci/perf-t0344-before`, 15 runs. After: the task's final tree, 11 runs, by turns with the runs before. macOS 15 runner at 60 Hz for the app, Linux for the daemon. The table has the median and, in brackets, the lowest and the highest run.

| CI name | Before | After |
|---|---|---|
| `task_switch_seen_draw_p50_ms` | 8.23 (6.9–11.28) | 7.17 (6.34–8.52) |
| `task_switch_seen_p50_ms` | 18.44 (14.43–23.82) | 18.6 (15.13–21.39) |
| `task_switch_seen_p95_ms` | 27.05 (23.09–33.95) | 26.61 (23.34–32.83) |
| `task_switch_unseen_p50_ms` | 17.15 (14.06–22.53) | 18.42 (12.11–22.75) |
| `task_switch_unseen_p95_ms` | 27 (20.52–32.37) | 26.03 (19.59–40.08) |
| `diff_click_draw_p50_ms` | 7.85 (5.95–10.41) | 5.14 (3.62–6.42) |
| `diff_click_draw_p95_ms` | 12.3 (6.77–16.54) | 10.03 (7.33–12.03) |
| `event_ui_p95_ms` | 0.97 (0.82–1.46) | 0.36 (0.27–0.54) |
| `event_to_row_p95_ms` | 29.93 (25.32–40.79) | 33.08 (24.5–41.81) |
| `board_frame_p50_ms` | 8.24 (5.66–12.63) | 8.46 (7.28–13.79) |
| `board_frame_p95_ms` | 13.78 (6.21–20.11) | 15.91 (11.2–19.95) |
| `palette_key_p50_ms` | 16.85 (11.52–19.2) | 18.13 (14.86–20.84) |
| `palette_key_p95_ms` | 23.32 (17.19–34.6) | 25.63 (22.56–34.64) |
| `editor_type_5000_p50_ms` | 16.63 (15.13–20.16) | 17.95 (15.06–19.77) |
| `diff_open_10000_p50_ms` | 33.58 (28.76–36.56) | 37.59 (30.42–43.8) |
| `resize_frame_p99_ms` | 37.12 (32.09–50.19) | 39.47 (35.15–42.34) |
| `first_frame_ms` | 160 (98–245) | 156.7 (111.8–180.6) |
| `first_data_ms` | 232.4 (136.1–377.5) | 231.4 (164.5–266.9) |
| `slow_shell_first_frame_ms` | 192 (98.8–430.2) | 158 (116.7–324.2) |
| `app_rss_mb` | 189.44 (186.61–190.67) | 179.73 (178.08–181.56) |
| `table_focus_cpu_pct` | 1.9 (1.3–3.1) | 2.1 (1.6–2.2) |
| `table_background_cpu_pct` | 0.9 (0.6–1.2) | 0.9 (0.8–1.3) |
| `daemon_busy_rss_mb` | 538.6 (533–552.8) | 424.6 (421.1–426) |
| `daemon_idle_rss_mb` | 11.4 (11.3–11.5) | 12 (11.8–12.1) |
| `task_init_2000_ms` | 199.43 (121.18–293.83) | 201.01 (138.54–291.15) |
| `hook_p50_ms` | 0.88 (0.67–1.02) | 0.81 (0.51–1.21) |
| `hook_p95_ms` | 7.58 (4.41–11.95) | 9.04 (6.71–20.44) |
| `hook_single_p50_ms` | 0.28 (0.11–0.29) | 0.28 (0.22–0.29) |
| `hook_single_p95_ms` | 0.38 (0.22–0.63) | 0.42 (0.27–0.61) |
| `hook_paced_p95_ms` | 0.92 (0.33–6.06) | 1.19 (0.66–4.4) |
| `echo_flood_p95_ms` | 0.8 (0.6–1) | 0.9 (0.6–1) |
| `echo_agents_p95_ms` | 0 (0–0.2) | 0 (0–0) |

What was done (the report of the task has the finding ids):

- Terminal path: only the terminal's own view is a cached view. Before, the workspace and the grid were cached views around it, and gpui does not reuse a cached view inside one that draws again, so each terminal wake drew the whole path. The Changes, Docs and editor bodies are cached inside the workspace view instead.
- Terminal frame: the laid-out cells are kept while the screen, the size and the theme are the same, so a frame for a cursor blink or the scrollbar fade does not lay the cells out again. A sync copies into the buffer of the copy before. The scrollbar fade keeps one timer.
- Views that drew for data they do not show: the workspace view, the details panel and the task list follow only their own parts of the dashboard. A selection or a column width has its own part.
- Changes panel: the tree, the folder keys and the rows are built once per list, not per frame. The picker builds its menu on click.
- Files tree, sidebar tree, code view contrast pass, the text layout build, a new line in the editor: less work and fewer copies per frame or key.
- Daemon: a hook reads only the `stage.started` events (one narrow query) and reads them after the store lock; the web assets are served from static bytes; the git graph is kept until a ref changes; the pasted-prompt ticker thread ends when nothing is held; the old side of a diff and an original image are read with one git process (was 3 and 2).
- Tasks are shared pointers (`Arc<Task>`) from the dashboard data to the table, the board, the sidebar and the palette: a task event copies no task, and a row compares by address first. A task event names its task, so the notifier checks one task.
- Second round, app: the History graph is shared, not copied per frame; a shown diff keeps its texts once; a CRLF file is normalized once per read; the editor's find borrows the text; a new code view lays out once; `view.json` is written at the end of a panel drag and 5 s after a seen mark (flushed at quit); the dashboard tells its followers through one signal, so a change of Activity, Usage, Terminals or Preparing draws no window frame by itself; a hidden terminal drops its kept frame.
- Second round, daemon: a hook that asks for input reads the last events, not the whole log; the PR watcher runs one `git for-each-ref` per project, not one per task; the launch watch reads a chunk outside the lock every terminal shares.
- Release profile: `strip = "symbols"`. The app binary of a perf build goes from 47.6 to 38.2 MB, the daemon from 11.2 to 8.9 MB. LTO was tried and not kept (no gain, the build takes 2.7 to 3.7 times as long). `perf.yml` builds with `CARGO_PROFILE_RELEASE_STRIP=none`, because its profiles need the function names, and reads the binary sizes on a stripped copy.
- Bench: `diff_click` waits for the frame that shows the diff and has 20 runs (was the next frame of any kind, 5 runs). `daemon_busy_grown_mb` is the growth of the busy-shells bench alone. `app_rss_mb` is read before the new terminal flood flow.

Notes on the numbers:

- New rows, shown with no target yet (`REPORTED` in `scripts/perf-check.py`): `term_draws_per_wake` is the window's draws per output event of one printing pane in a grid of 6, and `term_flood_frame_p95_ms` the frame times while it prints (`app/flow_bench_term.rs`).
- `diff_click_p50_ms` / `_p95_ms` do not compare with earlier runs: 33.1 / 42.4 ms now against 18.7 / 24.8, because the flow now ends at the frame with the diff, one frame later than the frame it timed before. Read `diff_click_draw_*`.
- `daemon_busy_rss_mb` 539 to 425 MB is the bench order, not the daemon: the busy-shells bench now runs right after the idle shells, before the benches whose freed memory stayed in the process RSS. `daemon_busy_grown_mb` (412.6) is the number to follow.
- New daemon row `daemon_idle_shell_kib`: the RSS growth for one of the 30 idle shells. `daemon_idle_30_shells_rss_mb` is `daemon_idle_rss_mb` (the RSS of the whole test process) under a clearer name; the old name stays for the baselines.
- New daemon row `daemon_busy_shell_mb`: `daemon_busy_grown_mb` for one of the 30 busy shells, to read against the 10 MB history budget of a terminal.
- New daemon rows `hook_staged_single_p50_ms`, `hook_staged_paced_p95_ms`, `hook_staged_paced_max_ms`: the hook on the wiring of `start.rs` (`daemon_bench_parts/staged_hooks.rs`): the stage runner finds the lane from a `.natamux.json` with prompts, a dashboard listens on the event bus, the open shells keep the session, the usage service hears each turn end, each task has 500 events and the store 2,000 finished tasks. The runner is not started, so no agent launches. The `hook_*` rows stay the bare service.
- New app rows `terminal_key_to_glyph_p95_ms`, `terminal_key_to_echo_p95_ms` and the same with `terminal_key_flood_`: 60 letters typed 150 ms apart into a pane whose fake terminal echoes them, in a quiet grid of 6 and while another pane prints; the same definition as gate 2, (`app/flow_bench_term.rs`). T-0396 changed the end of the glyph time: it is now the end of the draw that holds the echo, not the next refresh (see "How each number is measured").
- New app rows `app_rss_per_terminal_mb` and `app_rss_per_hidden_terminal_mb`: the RSS growth per terminal for 6 panes whose screens come with a full history (120-col lines, `scrollback_lines(120)` of them), once shown and once hidden with `set_visible(false)`; `app_rss_per_empty_terminal_mb` and `app_rss_per_hidden_empty_terminal_mb` the same with empty screens. One run per flows run, so read the median of the 5.
- New start steps `keymap_ms`, `menus_ms`, `window_open_ms`, and `first_draw_ms` (the end of the start code to the first frame), and `app_rss_smoke_mb`, the RSS at the end of `--smoke`.
- New idle rows `table_focus_draws` and the `task_*` case of `motion-cost.sh` (task T-0146 open), now a perf.yml step that may fail on the script's own limits; both cases also save a 10 s profile with focus (`perf/motion*-focus-sample.txt`).
- New rows `app_binary_mb`, `daemon_binary_mb`, `cli_binary_mb`: read on a stripped copy of a build with no debug info.
- New rows `gate2_*` (key to glyph and echo, hidden draws and CPU, show latency, pane frames): `scripts/gate2-ci.sh` runs `--gate2 --terminals 30 --output agent` on a real daemon with a temp `HOME`, repo and data folder; the step may fail without failing the job.
- New daemon rows from `tests/terminal_bench.rs`, now a step of the perf.yml daemon job: `parse_plain_mb_s` and `parse_sgr_mb_s` (higher is better), `flood_*` and `tui_*` (`frames_per_s`, `bytes_per_frame`, `wire_over_raw`), and `snapshot_<cols>_<style>_bytes` / `_serialize_ms` at 80, 120 and 200 cols.
- Start: the three start rows moved with the runner on both sides (98 to 245 ms before, 112 to 181 ms after for `first_frame_ms`) and failed their gate in runs of both sides. No fix adds work before the first frame.
- `task_switch_seen_p50_ms` and the other whole-action times hold the wait for the display's next refresh and moved with the runner between the batches of runs (15 to 20 ms before). Read the `_draw` rows: the frame of a seen switch went from 8.2 to 7.2 ms, of a diff click from 7.9 to 5.1 ms.
- `event_ui_p95_ms` 0.97 to 0.36 ms: the task list as shared pointers. It is under its 1 ms target in every run.
- `app_rss_mb` 189.4 to 179.7 MB. It is now read before the terminal flows.
- Hooks: `hook_p95_ms` 7.6 to 9.0 ms and `hook_paced_p95_ms` 0.92 to 1.19 ms on the median, with every value after inside the range before. The hook bench (`NoStages`) does not reach the hook code this round changed; the values come in two groups on both sides, which points at two kinds of runner. Stalls over 50 ms showed on both sides. The new `hook_staged_*` rows run the real path.
- A terminal with a full history costs the app about 11.7 MB and the daemon about 13.8 MB; hidden, the app still holds 11.9 MB. The history is the cost, not the view.
- Focused idle draws (`table_focus_draws`, about 1.9 a second): the focused profile shows the sidebar's workspace tree and a skeleton view under the frame step, about 0.5% of the main thread. This is the motion of a running row.

The new rows, median of the 11 runs after:

| CI name | Final tree, 11 runs |
|---|---|
| `term_draws_per_wake` | 0.68 (0.64–0.73) |
| `term_flood_frame_p95_ms` | 19.13 (18.67–20.19) |
| `terminal_key_to_glyph_p95_ms` | 33.8 (33.27–34.11) |
| `terminal_key_to_echo_p95_ms` | 3.31 (2.1–5.85) |
| `app_rss_per_terminal_mb` | 11.72 (11.51–11.81) |
| `app_rss_per_hidden_terminal_mb` | 11.85 (11.62–12.01) |
| `app_rss_per_empty_terminal_mb` | 0.47 (0.39–0.81) |
| `app_rss_smoke_mb` | 72.1 (71.8–72.9) |
| `daemon_idle_shell_kib` | 241 (237–249) |
| `daemon_busy_shell_mb` | 13.8 (13.6–13.8) |
| `hook_staged_single_p50_ms` | 0.49 (0.39–0.56) |
| `hook_staged_paced_p95_ms` | 3.2 (1.9–7.69) |
| `first_draw_ms` | 11 (8.7–15.2) |
| `window_open_ms` | 59.8 (42.8–68.4) |
| `menus_ms` | 18.5 (12.3–26.8) |
| `keymap_ms` | 0.2 (0.2–0.3) |
| `task_focus_cpu_pct` | 2.5 (2.2–3) |
| `task_focus_draws` | 1.79 (1.43–2) |
| `gate2_key_to_glyph_p95_ms` | 34.04 (33.5–34.67) |
| `gate2_key_to_echo_p95_ms` | 2.63 (1.19–4.32) |
| `gate2_panes_frame_p99_ms` | 24.24 (23.42–25.01) |
| `gate2_hidden_cpu_pct` | 1.1 (0.92–1.53) |
| `gate2_hidden_draws_per_s` | 0.09 (0.09–0.09) |
| `parse_plain_mb_s` | 95.3 (73.9–201.5) |
| `parse_sgr_mb_s` | 122.4 (81.2–203.9) |
| `flood_frames_per_s` | 574.4 (498.2–602.2) |
| `tui_frames_per_s` | 785.9 (649.7–847.1) |
| `app_binary_mb` | 40.29 (40.29–40.29) |
| `daemon_binary_mb` | 8.94 (8.94–8.94) |
| `cli_binary_mb` | 1.86 (1.86–1.86) |

## Fourth round: long lists, large files, echo (T-0396, 2026-12-01)

New bench rows came first (a file tree of 5,000 rows, a Changes list of 2,000 files, typing in a 50,000-line file, a live update of a 10,000-line diff, a full terminal grid, a resize with full panes, a task switch with 1,000 tasks, an echo next to a flood, a folder scan next to hooks). Then seven fixes that needed no number, and the fixes of "Decisions from the numbers" below.

"Before" is `main` (c8099900) plus the new bench rows; "after" is the branch. 10 `perf.yml` runs of each, pushed at the same time, so both sides share the runners of the hour. Median (lowest–highest), times in ms.

| Number | Before | After |
|---|---|---|
| `file_tree_5000_frame_p50_ms` | 314.0 (254.6–419.8) | 6.4 (5.8–7.3) |
| `file_tree_5000_frame_p95_ms` | 395.1 (260.9–532.5) | 11.6 (8.7–13.1) |
| `editor_type_50000_draw_p50_ms` | 29.9 (23.9–37.1) | 13.6 (10.9–15.1) |
| `editor_type_50000_draw_p95_ms` | 40.2 (29.1–50.1) | 19.1 (16.8–22.1) |
| `editor_type_50000_p50_ms` | 42.0 (37.4–48.6) | 25.9 (23.2–27.0) |
| `editor_type_5000_draw_p50_ms` | 10.5 (9.5–12.1) | 7.2 (5.4–7.7) |
| `diff_update_10000_main_ms` | 29.7 (27.7–32.7) | 11.4 (10.8–12.7) |
| `echo_split_p95_ms` | 6.8 (6.6–7.0) | 2.4 (2.1–2.7) |
| `echo_flood_p95_ms` | 0.8 (0.7–0.9) | 0.85 (0.6–1.1) |
| `board_frame_p50_ms` | 14.3 (12.6–17.9) | 10.8 (10.1–13.6) |
| `board_frame_p95_ms` | 19.1 (15.9–21.6) | 14.9 (13.3–18.6) |
| `board_select_frame_p50_ms` (second batch) | 14.7 (13.3–20.1) | 11.5 (8.6–12.1) |
| `board_select_frame_p95_ms` (second batch) | 18.4 (15.1–23.7) | 18.1 (13.7–22.5) |
| `changes_list_ms` | 69.6 (54.5–86.9) | 54.7 (47.4–86.2) |
| `changes_pick_2000_draw_p50_ms` | 5.9 (4.6–8.4) | 5.8 (4.9–7.1) |
| `task_switch_seen_1000_draw_p50_ms` | 21.3 (13.9–25.5) | 20.5 (11.9–22.3) |
| `task_switch_seen_draw_p50_ms` | 14.1 (10.4–18.6) | 13.4 (9.6–14.3) |
| `hook_folder_scan_stall_max_ms` | 60.7 (12.7–417.8) | 100.8 (8.0–276.1) |
| `terminal_key_to_glyph_p95_ms` | 26.7 (25.5–29.7) | 27.2 (25.2–29.4) |
| `gate2_key_to_glyph_p95_ms` | 22.2 (20.8–23.5) | 21.5 (20.7–23.8) |
| `term_grid_draw_p95_ms` | 7.7 (7.0–10.1) | 7.9 (6.9–9.7) |
| `resize_frame_p99_ms` / `resize_full_frame_p99_ms` | 41.3 / 47.5 | 41.3 / 47.6 |
| `menus_ms` | 22.6 (10.8–85.7) | 16.4 (13.7–42.7) |
| `app_rss_mb` | 179.6 (178.0–181.1) | 180.9 (178.1–183.8) |

What was done:

- **Files tree** (`files/file_tree.rs`): a gpui `list` builds only the rows in view; a cursor key reveals its row. A frame with 5,000 open rows went from 314 to 6 ms.
- **Typing in a large file**: a key lays out only the lines it changed; the lines before and after are kept and moved (`text_view/layout_edit.rs`). The gutter and the text paint start at the first line in view. The parser takes its edit from the model's own edits, with a kept index of line starts, so no byte diff and no copy of the file per key. The draft store wakes its observers only when a file turns dirty or clean, not on every key.
- **Live update of a shown diff**: for texts over 128 KiB together, the line diff, the side rows and the text edits are worked out on a background thread. A result older than the newest read is dropped; the old rows stay on screen until then; caret and scroll stay. The old parse tree is edited, not built again.
- **Echo next to output** (`terminals/session_output.rs`): a chunk under 256 bytes that comes within 40 ms of input to the same session is sent at once, not after the 4 ms coalesce wait. Floods are batched as before (`echo_flood_p95_ms` did not move).
- **Board**: a column measures its cards again only after card data changed, a "Show N more" or an unfold, not on every frame. A moved selection draws the new highlight and measures nothing (`board_select_frame_p50_ms` 14.7 to 11.5 ms; the p95 moved only inside the noise, 18.4 to 18.1 ms). The two `board_select` rows come from a second batch, after a review fix: 10 runs before and 9 after, again at the same time.
- **Changes list read** (`natamux-git/src/changes.rs`): the line counts of tracked files are read on a second thread next to the status.
- **Menus** (macOS): the menu bar is set after the first frame.
- **Markdown preview**: parsed again only after the text changed.
- **Terminal key**: a key that changes nothing on screen (caret already shown, no bell, no selection) asks for no draw.
- **Hooks and the task folder**: the folder pass reads the folder and the file times outside the store lock, and a hook looks its task up in memory first; it scans only when the task is not found.

What did not move, and why:

- `terminal_key_to_glyph_p95_ms` stays at 27 ms in the flows, over the 25 ms asked for. `gate2_key_to_glyph_p95_ms`, the same path in the smoke run with a real daemon, is 21.5 ms. The flows row is the echo inside the app (5–7 ms) plus one refresh plus the draw; the saved draw of a key does not show in a p95.
- `hook_folder_scan_stall_max_ms` is a max of about 10,000 hooks on a shared runner: 8 to 418 ms on both sides. `hook_paced_max_ms`, which has no folder scan at all, shows the same stalls (4–265 ms). So the row measures the runner's disk, as found for the paced hooks in the third round. The change is covered by its tests, not by this row.
- `task_switch_seen_1000_draw_p50_ms`: the tree now measures only the two lines a switch changed, but the row is inside the noise (21.3 to 20.5 ms). The cost of a switch with 1,000 tasks is elsewhere in the frame; not found yet.
- `term_grid_draw_p50_ms` and `term_flood_draw_p50_ms` are about 0.07 ms, as most frames in those flows draw nothing. Read the p95.

## Fifth round: the owner's scale (T-0438, 2026-12-11)

The rows of "Rows of the owner's scale" came first (300 shells, 100,000 files, 1,500 and 3,000 tasks, 20,000 changed files, a 100,000-line diff). Then the fixes of Part B and the Part C steps below.

All numbers come from GitHub macOS CI runners (the daemon bench from the `perf.yml` daemon job, runner `cores=4`). Median (lowest–highest), times in ms. Not every job has the 10 runs a side the spec asks for. The true counts per side (CI runs of `perf.yml`; "before" is `main` plus the new bench rows):

- Daemon bench: 15 before (three jobs of 5; run 48773582700 is the third) and 20 after: snapshot 16 and snapshot 18 (5 each; run 48732980033 and run 48751752296), and 10 of the final tree (snapshots 19 and 20, 5 each; run 48775118423 and run 48795593398). The first two tables of this round use snapshot 16 and snapshot 18 against the first 10 before runs. Snapshot 18 differs from 16 by a few small code changes (the scheduler wake, the Changes tree, editor find, the Progress list, the terminal element). Snapshots 19 and 20 hold the fixes of the first review and are the same code but for two tests and formatting; the table "Final tree" below gives them against all before runs.
- App flows: 8 runs before (one flows run in each of three before jobs, and 5 in run 48773582700, whose step ran out of its 200 minutes in the sixth run: the old tree takes about 40 minutes a run) and 15 after (5 of snapshot 16, 5 of snapshot 18, 5 of the final tree, snapshot 20). The first table uses the first two before runs, the table "Rows of the acceptance list" the first three, the table "Final tree" all 8. So the final tree has 5 flows runs, not 10: the flows job of snapshot 19 ran, but its artifact upload timed out (`ETIMEDOUT`), and its rerun found no macOS runner in time.
- The 1,000-task switch flow: 15 after (5 of the final tree), none before (the flow is new in this round; the main run of 2026-12-08 holds one median).
- Gate 2: 5 runs before (30 terminals only; 300 terminals has no before) and 15 after (5 of snapshot 16, before the scheduler fix; 5 of snapshot 18; 5 of the final tree).
- Packages: 1 before, 3 after.
- The runs of the tables up to "Final tree" did not go by turns as the spec asks: the two daemon jobs of the final tree both ran on slow runners. The table "Paired runs" does: 5 before and 5 after runs started together, 25 daemon runs, 10 flows runs and 10 gate 2 runs a side. Where the two disagree, "Paired runs" counts.
- Runner speed differs by up to 2x between runs. `task_init_2000_ms` (not changed in this round) is 133 to 309 ms across the runs. A row that moves inside that spread is not a regression and not a gain.
- `main` stops at 64 shells (`MAX_SESSIONS`; `shells_used_open_300` is 64 before and 300 after). A row of 300 shells has no honest "before" from `main`: the 300-shell "before" below is the one run of the tree after B-T4 and before C-T1 (4,456 MB).
- `start_agent_5000_ms` has no before number (0.0, the stage start did not run there).

Before and after, same size on both sides (snapshot 16):

| Number | Before | After |
|---|---|---|
| `progress_frame_3000x50_ms` | 6,278 (6,093–6,462) | 29.2 (28.5–31.8) |
| `progress_pulse_100_draw_p95_ms` | 28,814 (28,139–29,488) | 19.5 (18.3–21.3) |
| `changes_pick_20000_draw_p95_ms` | 6,553 (6,066–7,040) | 13.7 (13.2–16.5) |
| `changes_pick_20000_draw_p50_ms` | 5,354 (5,323–5,385) | 10.0 (9.3–10.6) |
| `details_progress_100stages_frame_ms` | 65.7 (62.2–69.2) | 23.4 (14.5–24.6) |
| `task_switch_seen_3000x50_draw_p50_ms` | 52.9 (39.4–66.4) | 20.5 (18.7–24.7) |
| `click_task_row_1500_draw_p95_ms` | 32.4 (31.1–33.8) | 16.9 (13.0–19.4) |
| `scroll_sidebar_1500_frame_p95_ms` | 10.5 (9.5–11.5) | 9.6 (8.9–13.7) |
| `diff_scroll_100000_frame_p95_ms` | 54.7 (50.9–58.5) | 14.4 (13.7–19.4) |
| `go_to_file_key_100k_p95_ms` | 113.1 (104.6–121.5) | 25.7 (23.9–27.4) |
| `tree_build_3000x50_ms` | 10.8 (7.8–13.8) | 5.1 (3.9–8.2) |
| `list_event_3000_ms` | 134.2 (128.6–139.8) | 36.7 (31.2–39.8) |
| `event_ui_3000_p95_us` | 87,869 (74,589–101,149) | 7,295 (6,108–10,357) |
| `start_300_agents_ms` | 2,551 (1,977–3,125) | 1,106 (894.9–1,351) |
| `editor_jump_1mb_ms` | 131.7 (123.8–139.7) | 48.4 (44.4–51.0) |
| `menu_open_200_draw_ms` | 41.3 (38.0–44.7) | 21.5 (21.2–24.6) |
| `term_tui_spinner_draw_p95_ms` | 9.6 (7.6–11.5) | 8.8 (7.6–10.1) |
| `editor_type_50000_p50_ms` | 246.9 (233.3–260.4) | 23.1 (22.3–24.8) |
| `editor_type_5000_p50_ms` | 37.7 (34.6–40.9) | 18.5 (16.1–21.4) |
| `editor_hold_key_50000_frame_p95_ms` | new row, no before | 11.5 (8.1–12.7) |
| `term_select_draw_p95_ms` | 12.1 (6.5–17.7) | 6.7 (6.1–10.8) |
| `changes_update_20000_main_ms` | 5,423 (4,057–6,789) | 15.6 (12.8–18.8) |
| `find_in_files_100k_ms` | 4,937 (3,907–6,159) | 1,286 (1,227–1,347) |
| `find_in_files_regex_100k_ms` | 971.9 (793.9–1,148) | 114.7 (109.5–122.6) |
| `index_definitions_p95_us` | 35,512 (29,187–62,807) | 8,444 (8,016–12,512) |
| `index_open_from_disk_ms` | 516.1 (421.0–615.5) | 0.048 (0.041–0.069) |
| `task_delete_100k_ms` | 4,413 (920.6–8,380) | 18.7 (16.0–21.4) |
| `apply_event_alloc_kib` | 88.1 (88.0–88.1) | 50.1 (50.0–50.1) |
| `diff_stats_300_expiry_spawns` | 601 | 0 |
| `daemon_busy_300_rss_mb` | 1,350 (1,303–1,373; 64 shells on `main`; 4,456 on the tree after B-T4, 1 run) | 2,787 (2,784–2,793) |
| `daemon_ring_shell_mb` | 9.1 (8.2–10.4; 64 shells) | 0 (0–5.3) |
| `daemon_binary_mb` | 56.23 | 29.19 |
| `syntax_grammars_mb` | 42.7 (first branch tree, no `main` number) | 16.5 |
| `app_binary_mb`, `cli_binary_mb` | 74.89, 1.97 | 75.02, 1.95 |
| `dmg_mb`, `bundle_mb` | 32.61, 135.73 (1 run) | 19.85, 108.79 (1 run) |
| `windows_installer_mb` | 18.46 (first branch tree) | 16.98 |
| `appimage_mb`, `linux_targz_mb` | 31.73, 34.78 (first branch tree) | 29.49, 32.11 |

Cause of the editor typing rows: the editor header's symbol lookup (the breadcrumbs of T-0425) built the whole outline on every key. It now builds only the items under the caret. `editor_type_50000_p50_ms` fell from 233–260 (main) and 275 (first branch tree) to 23.1 ms.

What was done:

- B-T (terminals): the 300-shell daemon keeps 2,787 MB instead of 4,456 MB; `daemon_ring_shell_mb` 9.1 to 0; `term_select_draw_p95_ms` 12.1 to 6.7 ms.
- B-D (diff, Changes): `changes_pick_20000_draw_p95_ms` 6,553 to 13.7 ms, `changes_update_20000_main_ms` 5,423 to 15.6 ms, `diff_scroll_100000_frame_p95_ms` 54.7 to 14.4 ms, `diff_stats_300_expiry_spawns` 601 to 0.
- B-E (editor, index, search): `editor_type_50000_p50_ms` 247 to 23.1 ms, `editor_jump_1mb_ms` 131.7 to 48.4 ms, `index_open_from_disk_ms` 516 to 0.05 ms, `find_in_files_100k_ms` 4,937 to 1,286 ms, `index_definitions_p95_us` 35,512 to 8,444 us, `go_to_file_key_100k_p95_ms` 113 to 25.7 ms.
- B-W (worktrees, tasks): `task_delete_100k_ms` 4,413 to 18.7 ms (before: 921 to 8,380 ms between runs).
- B-K (events, hooks): `apply_event_alloc_kib` 88.1 to 50.1; `event_ui_3000_p95_us` 87,869 to 7,295 us; `list_event_3000_ms` 134 to 36.7 ms.
- B-S (sidebar, Progress, menus): `progress_frame_3000x50_ms` 6,278 to 29.2 ms (B-S7), `progress_pulse_100_draw_p95_ms` 28,814 to 19.5 ms, `menu_open_200_draw_ms` 41.3 to 21.5 ms, `start_300_agents_ms` 2,551 to 1,106 ms.
- B-Z (size): `daemon_binary_mb` 56.2 to 29.2 and `syntax_grammars_mb` 42.7 to 16.5 (C-Z1); the packages are `dmg_mb` 19.85, `windows_installer_mb` 16.98, `appimage_mb` 29.49, `linux_targz_mb` 32.11.

### Rows of the acceptance list

Each row with its before and its after. Median (lowest-highest) and the run count; "S16" is snapshot 16 and "S18" snapshot 18 (5 runs each). Before: 10 daemon runs (two jobs of 5) or 3 app runs. Two before jobs ran on a slower runner than the others (`index_build_100k_ms` 10.2-10.7 s against 6.0-6.2 s), so a before median that mixes the two reads high for most daemon rows; the single jobs are given where that matters.

| Row | Before | After S16 | After S18 | Reading |
|---|---|---|---|---|
| `term_find_stall_max_ms` | 28.6 (25.1-28.6), 3 | 23.4 (23.1-28.1) | 26.6 (22.9-33.4) | Lower in S16 (-18%), S18 overlaps the before range: a small gain at best (B-T2 cuts the lock into slices of rows) |
| `close_all_64_ms` (same size) | 2.85 (1.56-4.28), 10 | 1.98 (1.90-2.11) | 1.51 (1.48-1.75) | Lower at the same size (B-T5: closes that wait share one `ps -A`) |
| `close_all_300_ms` | 2.81 (1.57-3.88), 10, 64 shells | 9.55 (9.37-9.86), 300 shells | 7.79 (6.59-12.1), 300 shells | Not the same size: `main` stops at 64 shells, so its "300" closes 64. Per shell 0.044 ms before, 0.032 and 0.026 ms after. Paired runs: 1.90 ms for 64 shells (0.030 ms a shell) and 9.42 ms for 300 (0.031 ms a shell): the same cost a shell. The same-size row is `close_all_64_ms` |
| `diff_open_100000_ms` | 1,559 (1,338-1,584), 3 | 1,558 (1,470-1,631) | 1,503 (1,443-1,843) | Not lower: no change inside the spread. B-D3 made `side_rows` linear, so that part is not where the 1.5 s go; the bench does not split the open (git read, parse, rows), so what is left is not known |
| `hook_cwd_lookup_5000_p95_us` | 51.7 (31.2-74.0), 10: two jobs, 31.4 (31.2-32.0) and 73.3 (71.4-74.0) | 29.5 (26.8-31.9) | 32.7 (32.5-42.2) | Not lower in these snapshots, because the bench still called the old scan (`TaskService::task_for_hook` with a folder closure) while the hook service used `task_for_folder` (the folder map, B-K3). The bench calls `task_for_folder` now and the old function is gone. Paired runs: 31.3 (25.8–77.0) to 1.7 (1.3–4.4) us, 25 runs a side (see "Paired runs") |
| `term_tui_spinner_draw_p95_ms` | 8.29 (7.65-11.5), 3 | 8.75 (7.56-10.1) | 8.03 (7.80-9.43) | Inside the before range, no change (before runs: 11.5 and 7.65 and 8.3) |
| `changes_list_100k_ms` | 200 (126-275), 10: two jobs, 131 (126-135) and 271 (264-275) | 244 (207-266) | 134 (131-145) | No change on the same runner speed: 131 against 134 (fast), 271 against 244 (slow). The S16 daemon job read slow on several rows (`shells_open_300_ms` 9.8 s against 4.2 s in S18), so its median looks worse than the mixed before median. B-D1 counts the lines next to `git status` (`list_changes` runs both at once), so a faster count shows only when it is the longer of the two; the bench does not time them apart. Paired runs on equal runners: 135.4 (122.8–203.9) before, 136.5 (129.3–251.1) after, 15 runs a side: no change |
| `hook_staged_50stages_p95_us` | 1,184 (717-2,904), 10: 735 (717-852) and 2,205 (1,515-2,904) | 2,977 (2,573-5,527) | 502 (449-804) | Same runner speed: fast 735 to 502, slow 2,205 to 2,977 (ranges overlap only from 2,573 to 2,904). Not a regression: in the paired runs the before tree makes the same jump on a slower runner (see "Paired runs"). The old note (300 shells after, 64 before) was wrong: every shell is closed before this row runs in both trees |
| `task_switch_seen_1000_draw_p50_ms` | not measured before (the 1,000-task flow is new; `main` 2026-12-08: 17.4 ms, run count not kept) | 13.0 (9.13-16.7) | 10.4 (8.62-12.0) | 17.4 to 13.0 and 10.4 ms |
| `task_switch_seen_draw_p50_ms` (200 tasks) | 9.58 (7.00-9.66), 3; `main` 14.5 | 7.87 (4.04-9.37) | 7.75 (5.70-8.43) | 1.3 times it is 10.2 ms (S16) and 10.1 ms (S18). The ratio to the 1,000-task row is given in "Paired runs" |
| `shells_open_300_ms`, `shells_used_open_300`, `shells_refused_300` | 2,819 (1,516-3,894), 10; 64 shells used, 0 refused | 9,810 (9,176-11,423); 300 used, 0 refused | 4,187 (4,010-4,441); 300 used, 0 refused | 300 real shells open and print with no refused shell, and 64 close (`shells_used_close_64`). Before: 64 shells in 2.8 s; after: 300 shells in 4.2-9.8 s. Not the same size, so the times are not compared; `shells_open_100_ms` 2,739 (1,426-3,733) before at 64 shells, 2,842 and 1,185 after at 100 |
| `index_build_100k_ok`, `index_build_100k_ms` | true in 10 of 10; 8,205 (6,000-10,732) | true in 5 of 5; 6,335 (6,234-6,592) | true in 5 of 5; 6,083 (6,021-6,157) | The build of a 100,000-file worktree ends in every run on both sides. Fast job 6,066 before, 6,083 after: no change in time |
| `dmg_mb` | 32.61, 1 run (`bundle_mb` 135.73) | 19.85, 1 run | 18.89, 1 run | Lower by about 13 MB: the daemon binary is 29.19 MB, not 56.23 MB (C-Z1, fewer grammars). Replaces "not measured on `main`" above |
| `daemon_idle_rss_mb` | 14.7 (14.5-15.0), 10 | 19.2 (19.0-19.3) | 18.9 (18.8-19.0) | Worse, see below |
| `daemon_idle_shell_kib` | 268 (264-279), 10 | 215 (215-217) | 207 (204-212) | Lower per shell |
| `app_binary_mb` | 74.89, 3 builds | 75.02 | 75.02 | Worse by 0.13 MB (0.2%), see below |

`daemon_idle_rss_mb` 14.7 to 19.2 MB. The row is the RSS of the whole bench process with 30 idle shells, not of the daemon alone. Per shell the cost fell (268 to 215 KiB). So the base before the shells rose: RSS less 30 times the per-shell cost is about 6.8 MB in the first before run and about 13.0 MB in the first S16 run. The base is what the first bench step (`serialize()`, a screen filled with the largest history) and `setup()` leave in the process. Cause, by reading and not by a profile: the old screen held its history in a few large grid blocks, which a free returns to the system; the new one keeps the rows older than the 1,000 hot ones as one small string each (`ColdRows` in `natamux-screen/src/cold.rs`, `Box<str>` and an optional `Box<Style>` a row), thousands of small allocations that stay in the heap after the screen is dropped. No new limit, map or thread is created at start (`MAX_SESSIONS` 512 only bounds a check; the open file limit is raised, which costs no memory). The same history change lowers the busy row of 30 shells (`daemon_busy_rss_mb`) from 426 (424-429) to 279 (279-280) MB, 10 runs each side, so the cost moved from the busy shells to the base. The acceptance "not higher" is not met for this row. Left: to see it, run the bench with a heap profile (a Linux job); a `malloc_trim` after the first step would show if the memory is only heap that stays.

`app_binary_mb` 74.89 to 75.02. The before tree already holds the Part A bench flows, so they are not the cause. The rest is the app code of Part B: new files (the Progress virtual list, the tree patch and snapshot, the terminal find scan, cell blocks and rows, the highlight memo, diff spans, `seen_order`, the virtual context menu) net of the code they replaced. The app keeps all grammars (`all-grammars`), so the grammar change that cut the daemon does not apply to it. The size is one build per job: 74.97, 75.05, 75.05, 75.02, 75.02 across the five trees. A growth of 0.2% for the new code is taken as it is.

Frame rows over one frame (16.7 ms), what is left in each. By reading the code path, no profile of these frames was taken:

- `progress_frame_3000x50_ms` 29.2 ms (S18: 30.3 (28.9-34.5)). The measured frames are warm: the sections are kept (`BoardMemo`, keyed on the task pointers), so the grouping of 3,000 tasks is not in them. Per frame the board still deep-copies the stage list of each of the 50 projects (`settings_state` clones `data.settings.stages` for every repo), compares it with the kept one, makes a `quiet` flag and a pointer compare for each of the 3,000 tasks, and builds all items of all sections again (`board_items`) to compare them with the old ones; then it builds and lays out the rows in view with their stage cells. `progress_pulse_100_draw_p95_ms` (19.5 ms) pays the same per-frame work. Left: keep the copied stage lists and the quiet flags between frames (compare a version, not the lists), and skip `board_items` when the tasks, folds and settings did not change.
- `details_progress_100stages_frame_ms` 23.4 ms (S18: 23.5 (18.0-23.7)). The Progress tab builds the elements of all 100 stage cards, each with its connector, chips and file chip, in every frame (`timeline` and `Ctx::column`; the card lookup is a map since this round, which removed the scan, not the build). The list is not virtual. Left: only the cards in view, or cache the card elements of the stages that did not change.
- `task_switch_seen_3000x50_draw_p50_ms` 20.5 ms (S18: 20.1 (17.3-25.3)). A switch no longer groups the tasks (`TreeModel::patch`). It still clones the groups (3,000 task pointers, `groups.clone()`), compares the old and the new task list, and runs `TreeModel::from_groups`, which builds the cards, the rows under each task and the numbers of every group again. The same frame draws the main area of the new task. Left: patch the parts after the grouping too; how the frame splits between the sidebar and the main area is not measured.
- `click_task_row_1500_draw_p95_ms` 16.9 ms (S18: 14.9 (14.3-16.7)), so just over in S16 and inside one frame in S18. It is the same path as the switch with 1,500 tasks. Left: the same as the switch row.

`agents_grid_draws_per_event` stays near 0.93 (the 6-pane grid draws for almost every event of a task it does not show). Cause, by reading: the grid's own follow now skips events of hidden tasks (C-T6, `AgentPanes::follow`), but the sidebar notifies on every `Part::Tasks` change (`Sidebar::new`), and a notify of a view makes a window frame. `AgentPanes` is drawn inside Root and is not cached (`render_main` in `window_render.rs`: the workspace and the Agents grid draw with Root), so every window frame draws the grid again. The fix is a cached view for the grid, or no notify of the sidebar for a task that is not in view. B-S8 (the running ring as its own view) was dropped for the same reason: a notify of a child marks its parents dirty.

### Final tree

Snapshots 19 and 20 (after the fixes of the first review) against every before run. Median (lowest–highest), then the run count. The app rows of the final tree are 5 runs (snapshot 20), the daemon rows 10.

| Number | Before | After (final tree) |
|---|---|---|
| `progress_frame_3000x50_ms` | 8,487 (6,093–11,090), 8 | 33.1 (25.1–38.4), 5 |
| `progress_pulse_100_draw_p95_ms` | 37,253 (28,139–42,849), 8 | 22.2 (21.7–27.9), 5 |
| `changes_pick_20000_draw_p95_ms` | 7,852 (6,066–12,892), 8 | 18.4 (16.6–26.7), 5 |
| `changes_pick_20000_draw_p50_ms` | 6,193 (4,599–11,322), 8 | 13.3 (10.5–18.6), 5 |
| `details_progress_100stages_frame_ms` | 74.7 (62.2–87.1), 8 | 25.7 (19.5–28.6), 5 |
| `task_switch_seen_3000x50_draw_p50_ms` | 57.6 (39.4–78.6), 8 | 25.7 (21.1–28.6), 5 |
| `click_task_row_1500_draw_p95_ms` | 34.0 (31.1–47.5), 8 | 20.3 (17.2–24.2), 5 |
| `scroll_sidebar_1500_frame_p95_ms` | 13.8 (7.36–19.3), 8 | 8.94 (5.46–10.6), 5 |
| `diff_scroll_100000_frame_p95_ms` | 59.6 (50.9–77.4), 8 | 13.3 (12.6–18.2), 5 |
| `diff_open_100000_ms` | 1,582 (1,338–1,839), 8 | 1,433 (1,271–1,468), 5 |
| `go_to_file_key_100k_p95_ms` | 124 (105–139), 8 | 25.6 (24.2–28.3), 5 |
| `tree_build_3000x50_ms` | 9.58 (7.76–13.8), 8 | 5.86 (3.03–6.76), 5 |
| `list_event_3000_ms` | 150 (129–169), 8 | 36.4 (31.8–44.0), 5 |
| `event_ui_3000_p95_us` | 92,339 (74,589–108,763), 8 | 6,783 (5,821–12,126), 5 |
| `start_300_agents_ms` | 3,164 (1,977–3,873), 8 | 818 (585–1,099), 5 |
| `editor_jump_1mb_ms` | 143 (124–156), 8 | 49.1 (44.8–72.5), 5 |
| `editor_find_type_1mb_ms` | 70.0 (51.8–78.2), 8 | 66.8 (48.0–71.0), 5 |
| `menu_open_200_draw_ms` | 46.9 (38.0–59.1), 8 | 24.6 (22.1–32.5), 5 |
| `term_tui_spinner_draw_p95_ms` | 8.99 (7.65–11.5), 8 | 11.1 (7.76–14.5), 5 |
| `term_find_stall_max_ms` | 28.6 (25.1–34.3), 8 | 24.9 (20.4–27.3), 5 |
| `editor_type_50000_p50_ms` | 288 (233–360), 8 | 22.3 (22.2–25.0), 5 |
| `editor_type_5000_p50_ms` | 41.2 (34.6–43.7), 8 | 19.5 (13.7–22.0), 5 |
| `editor_hold_key_50000_frame_p95_ms` | no run | 6.36 (5.64–11.7), 5 |
| `term_select_draw_p95_ms` | 9.73 (6.46–18.0), 8 | 13.8 (6.87–16.0), 5 |
| `changes_update_20000_main_ms` | 7,020 (4,057–9,934), 8 | 18.5 (12.6–24.0), 5 |
| `task_switch_seen_draw_p50_ms` | 9.13 (6.85–11.1), 8 | 12.5 (5.58–15.6), 5 |
| `task_switch_seen_1000_draw_p50_ms` | no run | 13.2 (11.1–17.1), 5 |
| `agents_grid_draws_per_event` | 0.94 (0.91–0.97), 8 | 0.95 (0.92–0.97), 5 |
| `agents_grid_event_draw_ms` | 17.1 (14.7–19.2), 8 | 15.3 (13.8–18.4), 5 |
| `gate2_key_to_echo_p95_ms` | 1.48 (1.06–3.16), 5 | 1.47 (1.09–2.15), 5 |
| `gate2_key_to_glyph_p95_ms` | 22.2 (18.8–22.6), 5 | 22.8 (22.3–23.9), 5 |
| `gate2_300_key_to_echo_p95_ms` | no run | 2.24 (1.47–3.18), 5 |
| `gate2_300_key_to_glyph_p95_ms` | no run | 22.7 (21.3–25.0), 5 |
| `echo_agents_p95_ms` | 0.194 (0.024–0.206), 15 | 0.032 (0.029–0.034), 10 |
| `find_in_files_100k_ms` | 3,919 (3,862–6,159), 15 | 1,499 (1,313–1,710), 10 |
| `find_in_files_regex_100k_ms` | 825 (756–1,148), 15 | 125 (104–152), 10 |
| `index_definitions_p95_us` | 33,892 (17,227–62,807), 18 | 8,579 (8,142–11,143), 12 |
| `index_open_from_disk_ms` | 471 (407–616), 15 | 0.05 (0.046–0.054), 10 |
| `index_build_100k_ms` | 6,143 (5,796–25,499), 18 | 10,896 (8,188–25,331), 12 |
| `index_build_100k_ok` | 1.00, 18 | 1.00, 12 |
| `task_delete_100k_ms` | 942 (879–8,380), 15 | 16.6 (12.9–17.8), 10 |
| `apply_event_alloc_kib` | 88.1 (88.0–88.1), 15 | 50.1 (50.0–50.3), 10 |
| `diff_stats_300_expiry_spawns` | 601, 15 | 0, 10 |
| `close_all_64_ms` | 1.62 (1.34–4.28), 15 | 2.61 (2.40–4.08), 10 |
| `close_all_300_ms` | 1.83 (1.53–3.88), 15 | 14.6 (10.2–20.0), 10 |
| `hook_cwd_lookup_5000_p95_us` | 31.6 (29.3–74.0), 15 | 63.0 (38.0–123), 10 |
| `hook_staged_50stages_p95_us` | 842 (705–2,904), 15 | 2,768 (2,089–4,069), 10 |
| `changes_list_100k_ms` | 131 (112–275), 15 | 246 (178–300), 10 |
| `create_100k_ms` | 1,181 (1,141–3,610), 15 | 3,446 (2,045–5,407), 10 |
| `graph_read_ms` | 840 (718–969), 15 | 914 (854–959), 10 |
| `shells_open_300_ms` | 1,845 (997–3,894), 15 | 8,682 (5,066–15,137), 10 |
| `shells_used_open_300` | 64.0, 15 | 300, 10 |
| `shells_refused_300` | 0, 15 | 0, 10 |
| `parse_scaling_8_mb_s` | 149 (108–183), 15 | 68.5 (64.0–78.4), 10 |
| `parse_scaling_300_mb_s` | 91.9 (65.4–94.1), 15 | 72.6 (69.6–78.8), 10 |
| `task_init_2000_ms` | 133 (129–298), 15 | 238 (159–311), 10 |
| `daemon_busy_300_rss_mb` | 1,356 (1,303–1,373), 15 | 2,775 (2,760–2,797), 10 |
| `daemon_busy_rss_mb` | 429 (424–430), 15 | 279 (279–279), 10 |
| `daemon_ring_shell_mb` | 10.1 (8.19–10.4), 15 | 0 (0–4.16), 10 |
| `daemon_idle_rss_mb` | 14.7 (14.5–15.0), 15 | 18.8 (18.4–19.0), 10 |
| `daemon_idle_shell_kib` | 268 (264–279), 15 | 200 (197–206), 10 |
| `daemon_binary_mb` | 56.2, 4 | 29.2, 1 |
| `app_binary_mb` | 74.9, 4 | 73.2, 1 |
| `cli_binary_mb` | 1.97, 4 | 1.95, 1 |
| `dmg_mb` | 32.6, 1 | 18.5, 1 |
| `bundle_mb` | 136, 1 | 107, 1 |

How to read it:

- Control row: `task_init_2000_ms` has no code change in this round and reads 133 before and 238 after. Both daemon jobs of the final tree ran on slow runners (`parse_plain_mb_s` 46.6 and 58.3 MB/s; the same code gave 86.5 in snapshot 16). So a daemon row that is up to about 1.8 times worse here is the runner, not the code: `index_build_100k_ms`, `create_100k_ms`, `changes_list_100k_ms`, `graph_read_ms`, `close_all_64_ms`, `hook_cwd_lookup_5000_p95_us`, `hook_staged_50stages_p95_us`, `parse_scaling_8_mb_s`. The comparison at the same runner speed for these rows is in "Rows of the acceptance list". A real gain or loss in them cannot be told from these 10 runs; "Paired runs" below settles them.
- Daemon rows that are lower even on the slow runners: `find_in_files_100k_ms`, `find_in_files_regex_100k_ms`, `index_definitions_p95_us`, `index_open_from_disk_ms`, `task_delete_100k_ms`, `apply_event_alloc_kib`, `diff_stats_300_expiry_spawns`, `daemon_busy_rss_mb`, `daemon_ring_shell_mb`, `daemon_idle_shell_kib`, `echo_agents_p95_ms`.
- App rows that are lower with ranges that do not touch: the Progress, Changes, diff scroll, Go to File, event list, start of 300 agents, editor typing and jump, menu and click rows.
- App rows with no gain: `editor_find_type_1mb_ms`, `term_tui_spinner_draw_p95_ms`, `term_select_draw_p95_ms` (9.7 before, 13.8 after, ranges 6.5–18.0 and 6.9–16.0: the gain of snapshot 16 does not show in these 5 runs), `task_switch_seen_draw_p50_ms` (9.1 before, 12.5 after, ranges overlap), `agents_grid_draws_per_event`, `diff_open_100000_ms` (1,582 to 1,433, ranges overlap).
- The 1,000-task switch against the 200-task switch: see "Paired runs", the one place that gives the ratio that counts.
- Gate 2 key echo is the same as `main` (1.48 before, 1.47 after), also with 300 terminals (2.24 ms).
- `daemon_idle_rss_mb` stays worse (14.7 to 18.8 MB), cause above. `app_binary_mb` is 73.16 in the final tree (74.89 before, 75.02 in snapshots 16 and 18): lower, one build; which fix of the review removed the 1.9 MB was not looked at.
- `scripts/perf-baseline.json`: see "Paired runs".

### Paired runs (second review)

Five pairs of `perf.yml` runs, by turns: for each pair one run of the before tree and one of the final tree were pushed together and ran at the same time. Before is `main` plus the bench rows (commit 10573e43); after is the final tree with `task_for_folder` in the cwd bench. Each daemon job makes 5 bench runs, each app job 2 flows runs and 2 gate 2 runs. So a side has 25 daemon runs, 10 flows runs, 10 gate 2 runs and 5 package builds. Runs: before 48828596344, 48829284598, 48829294565, 48829303408, 48829311553; after 48828596049, 48829285833, 48829294826, 48829303562, 48829311482.

Median (lowest–highest), then the run count:

| Number | Before | After |
|---|---|---|
| `progress_frame_3000x50_ms` | 6,997 (2,879–9,229), 10 | 29.4 (22.1–39.0), 10 |
| `progress_pulse_100_draw_p95_ms` | 30,776 (22,473–36,398), 10 | 21.6 (17.4–31.4), 10 |
| `changes_pick_20000_draw_p95_ms` | 5,582 (4,422–8,993), 10 | 18.8 (15.1–25.4), 10 |
| `changes_pick_20000_draw_p50_ms` | 4,055 (3,382–7,665), 10 | 11.4 (9.44–18.1), 10 |
| `details_progress_100stages_frame_ms` | 72.2 (59.8–92.8), 10 | 23.4 (17.3–29.2), 10 |
| `task_switch_seen_3000x50_draw_p50_ms` | 47.8 (40.7–63.9), 10 | 23.4 (17.3–30.0), 10 |
| `click_task_row_1500_draw_p95_ms` | 32.5 (27.6–41.0), 10 | 18.2 (16.5–24.4), 10 |
| `scroll_sidebar_1500_frame_p95_ms` | 11.8 (7.71–15.3), 10 | 9.17 (7.23–11.1), 10 |
| `diff_scroll_100000_frame_p95_ms` | 55.0 (48.1–64.5), 10 | 14.4 (13.1–19.6), 10 |
| `diff_open_100000_ms` | 1,458 (1,345–2,069), 10 | 1,404 (1,265–1,735), 10 |
| `go_to_file_key_100k_p95_ms` | 113 (104–140), 10 | 26.4 (22.7–29.9), 10 |
| `tree_build_3000x50_ms` | 9.39 (8.67–14.4), 10 | 4.98 (2.43–9.34), 10 |
| `list_event_3000_ms` | 141 (135–168), 10 | 34.4 (28.9–48.0), 10 |
| `event_ui_3000_p95_us` | 80,100 (74,816–111,219), 10 | 8,544 (6,092–12,487), 10 |
| `start_300_agents_ms` | 2,443 (1,902–4,028), 10 | 1,089 (610–1,851), 10 |
| `editor_jump_1mb_ms` | 138 (127–155), 10 | 47.5 (43.9–69.4), 10 |
| `editor_find_type_1mb_ms` | 62.8 (52.4–81.2), 10 | 58.9 (51.6–81.7), 10 |
| `menu_open_200_draw_ms` | 42.4 (39.3–58.8), 10 | 22.3 (20.2–33.1), 10 |
| `term_tui_spinner_draw_p95_ms` | 10.5 (7.29–12.4), 10 | 10.4 (8.23–15.0), 10 |
| `term_find_stall_max_ms` | 25.9 (23.8–39.5), 10 | 26.4 (21.2–30.5), 10 |
| `editor_type_50000_p50_ms` | 249 (224–296), 10 | 23.2 (21.3–25.6), 10 |
| `editor_type_5000_p50_ms` | 37.3 (25.5–41.9), 10 | 17.5 (7.74–20.8), 10 |
| `editor_hold_key_50000_frame_p95_ms` | no run | 7.85 (5.27–12.1), 10 |
| `term_select_draw_p95_ms` | 8.91 (6.88–17.3), 10 | 12.9 (6.76–17.5), 10 |
| `changes_update_20000_main_ms` | 5,090 (2,850–9,038), 10 | 19.1 (11.0–23.9), 10 |
| `task_switch_seen_draw_p50_ms` | 7.21 (3.52–11.0), 10 | 6.38 (3.00–14.9), 10 |
| `task_switch_seen_1000_draw_p50_ms` | no run | 11.1 (5.04–21.2), 25 |
| `agents_grid_draws_per_event` | 0.945 (0.92–0.99), 10 | 0.925 (0.9–0.99), 10 |
| `agents_grid_event_draw_ms` | 16.1 (15.0–17.1), 10 | 13.3 (11.1–20.6), 10 |
| `gate2_key_to_echo_p95_ms` | 2.15 (1.16–2.63), 10 | 1.46 (1.10–3.35), 10 |
| `gate2_key_to_glyph_p95_ms` | 22.3 (20.5–23.6), 10 | 22.7 (21.5–26.0), 10 |
| `gate2_300_key_to_echo_p95_ms` | no run | 1.95 (1.19–4.67), 10 |
| `gate2_300_key_to_glyph_p95_ms` | no run | 22.2 (19.0–24.5), 10 |
| `echo_agents_p95_ms` | 0.03 (0.013–0.226), 25 | 0.024 (0.016–0.214), 25 |
| `find_in_files_100k_ms` | 3,952 (3,277–6,295), 25 | 1,267 (604–1,856), 25 |
| `find_in_files_regex_100k_ms` | 854 (649–1,149), 25 | 107 (70.3–133), 25 |
| `index_definitions_p95_us` | 33,908 (24,054–60,647), 30 | 8,190 (4,730–11,116), 30 |
| `index_open_from_disk_ms` | 451 (369–604), 25 | 0.055 (0.044–58.2), 25 |
| `index_build_100k_ms` | 7,436 (5,420–24,954), 30 | 7,242 (6,049–19,328), 30 |
| `index_build_100k_ok` | 1.00, 30 | 1.00, 30 |
| `task_delete_100k_ms` | 7,907 (905–18,906), 25 | 14.0 (10.3–16.7), 25 |
| `apply_event_alloc_kib` | 88.1 (88.0–88.1), 25 | 50.1 (50.0–50.3), 25 |
| `diff_stats_300_expiry_spawns` | 601, 25 | 0, 25 |
| `close_all_64_ms` | 2.10 (1.52–4.36), 25 | 1.97 (1.43–5.38), 25 |
| `close_all_300_ms` | 1.90 (1.53–3.76), 25 | 9.42 (7.03–12.8), 25 |
| `hook_cwd_lookup_5000_p95_us` | 31.3 (25.8–77.0), 25 | 1.70 (1.30–4.40), 25 |
| `hook_staged_50stages_p95_us` | 2,283 (628–16,108), 25 | 2,232 (439–24,596), 25 |
| `changes_list_100k_ms` | 188 (123–333), 25 | 228 (129–278), 25 |
| `create_100k_ms` | 2,313 (1,113–4,771), 25 | 2,738 (1,140–6,153), 25 |
| `graph_read_ms` | 812 (664–1,018), 25 | 773 (702–829), 25 |
| `shells_open_300_ms` | 2,635 (1,021–3,805), 25 | 8,865 (3,993–13,111), 25 |
| `shells_used_open_300` | 64.0, 25 | 300, 25 |
| `shells_refused_300` | 0, 25 | 0, 25 |
| `parse_scaling_8_mb_s` | 144 (96.5–174), 25 | 84.5 (72.9–99.2), 25 |
| `parse_scaling_300_mb_s` | 88.1 (63.2–97.7), 25 | 87.4 (80.5–107), 25 |
| `task_init_2000_ms` | 156 (130–298), 25 | 164 (132–222), 25 |
| `daemon_busy_300_rss_mb` | 1,355 (1,287–1,388), 25 | 2,777 (2,757–2,805), 25 |
| `daemon_busy_rss_mb` | 429 (423–430), 25 | 279 (279–280), 25 |
| `daemon_ring_shell_mb` | 10.1 (8.12–10.6), 25 | 0 (0–5.15), 25 |
| `daemon_idle_rss_mb` | 14.6 (14.3–15.1), 25 | 18.9 (18.5–19.4), 25 |
| `daemon_idle_shell_kib` | 269 (264–281), 25 | 208 (203–217), 25 |
| `daemon_binary_mb` | 56.2, 5 | 29.2, 5 |
| `app_binary_mb` | 74.9, 5 | 73.2, 5 |
| `cli_binary_mb` | 1.97, 5 | 1.95, 5 |
| `dmg_mb` | 32.6 (32.6–32.6), 5 | 18.5 (18.4–19.4), 5 |
| `bundle_mb` | 136, 5 | 107, 5 |

The runner still differs inside a pair. `task_init_2000_ms` (no code change) by pair, before and after: 296 and 219, 182 and 215, 134 and 134, 156 and 164, 132 and 134 ms. Pairs 3, 4 and 5 ran on equal runners; "equal runners" below means these three pairs, 15 daemon runs a side.

The three rows the first tables could not judge:

- `hook_cwd_lookup_5000_p95_us`: 31.3 (25.8–77.0) to 1.7 (1.3–4.4) us over all pairs, 30.0 to 1.7 us on equal runners. The ranges do not touch. The bench now calls `task_for_folder`, the folder map of B-K3 that the hook service uses.
- `changes_list_100k_ms`: no change. 135.4 (122.8–203.9) before and 136.5 (129.3–251.1) after on equal runners; 188 and 228 over all pairs, where the after side had the slower runner in pair 2.
- `hook_staged_50stages_p95_us`: not a regression. Job medians by pair, before and after: 2,731 and 3,475, 6,251 and 4,439, 799 and 517, 3,004 and 2,562, 715 and 555 us. The before tree makes the same jump from about 0.7 ms to 3 ms and more on a slower runner, so the 842 to 2,768 of "Final tree" was the runner class. On equal runners the row is 810 (628–7,637) before and 560 (439–2,950) after. One bench fault was found on the way and fixed: `staged_setup` never called `set_version_of`, so the kept steps (`StepMemo`) never hit and each hook copied the 50 stages under the store lock; the bench is wired as the daemon's start now. Still over the 1,000 us of C-K4 on the slower runners, in both trees.
- `close_all_300_ms` is not the same size on both sides (64 shells before, 300 after): 1.90 and 9.42 ms, 0.030 and 0.031 ms a shell. At the same size `close_all_64_ms` is 2.11 before and 1.97 after (1.90 and 1.55 on equal runners).

Real losses, on equal runners:

- Terminal parse speed: `parse_plain_mb_s` 135.7 (116.6–167.0) to 71.0 (69.6–92.8) MB/s, `parse_sgr_mb_s` 138.7 to 84.7, `parse_scaling_8_mb_s` 160 to 87.7. Cause, by reading and not by a profile: since C-T1 every write goes through `Screen::advance`, where `ScrollBound::piece` reads the bytes one by one before the parser reads them again, and each row that leaves the 1,000 hot rows is packed into a cold row. With 300 shells the row did not move (`parse_scaling_300_mb_s` 92.7 and 91.4): there the runner's 4 cores are the limit. `parse_small_writes_mb_s` 54.4 to 45.4. This is the price of the memory gain (`daemon_busy_rss_mb` 429 to 279 MB). Not fixed in this round; see "Follow-ups".
- `screen_resize_full_history_ms` 0.78 (0.56–0.97) to 7.4 (5.4–8.2) ms, 25 runs a side: the resize of a screen with full history now rebuilds the cold rows. The median is under the 8 ms of C-T3, some runs are over.
- `daemon_idle_rss_mb` 14.6 (14.3–15.1) to 18.9 (18.5–19.4) MB, cause in "Rows of the acceptance list".
- `echo_flood_300_p95_us` 663 to 809 us is not the same size (64 and 300 shells).

Other readings:

- Unchanged daemon rows on equal runners: `index_build_100k_ms` 6,053 and 6,203, `create_100k_ms` 1,307 and 1,243, `graph_read_ms` 774 and 742, `task_init_2000_ms` 133.5 and 134.4. Lower: `shell_spawn_p95_ms` 32.2 to 14.7 ms.
- App rows lower with ranges that do not touch: Progress, Changes, details, the 3,000-task switch, the click row, diff scroll, Go to File, the event rows, editor typing and jump, `changes_update_20000_main_ms`. `start_300_agents_ms` and `menu_open_200_draw_ms` are lower by half with ranges that just touch or stay apart.
- App rows with no change: `diff_open_100000_ms`, `editor_find_type_1mb_ms`, `term_tui_spinner_draw_p95_ms`, `term_find_stall_max_ms`, `scroll_sidebar_1500_frame_p95_ms`, `task_switch_seen_draw_p50_ms`, `agents_grid_draws_per_event`, gate 2. `term_select_draw_p95_ms` is 8.9 (6.9–17.3) before and 12.9 (6.8–17.5) after: the same range, so the gain of snapshot 16 (6.7 ms) is not confirmed. `terminal_key_to_glyph_p95_ms` 24.6 (20.4–29.7) and 27.2 (19.6–35.1), `terminal_key_to_echo_p95_ms` 4.2 (2.0–7.7) and 5.7 (0.3–9.7): ranges overlap.
- The 1,000-task switch against the 200-task switch. These paired runs are the ones that count: 11.1 ms (5.0–21.2, 25 runs of the 1,000-task step) over 6.4 ms (3.0–14.9, 10 flows runs) is 1.74 times. The 1.3 times asked for is not shown as met. The ratio is not steady: the 200-task row is 3.0 to 6.2 ms in the first flows run of each job and 6.6 to 14.9 ms in the second, and the two rows come from different steps of the job. The ratios of the earlier snapshots (1.65, 1.35, 1.06) came from 5 runs each and are replaced by this one.
- Sizes, 5 builds a side: `daemon_binary_mb` 56.2 to 29.2, `app_binary_mb` 74.9 to 73.2, `dmg_mb` 32.6 to 18.5, `bundle_mb` 136 to 107.
- `scripts/perf-baseline.json` holds the medians of these after runs (25 daemon runs, 10 flows runs). The 20% rule still fails a run on a runner much slower than the baseline's: "Check the numbers" is not a steady gate while the runners differ by 2 times.

### Decisions from the numbers

Number is the median of the runs above. "Built" and "Not built" follow the spec thresholds.

- C-T1 cold terminal history: `daemon_busy_300_rss_mb` over 2,048 MB, 4,456 MB. Built: 2,787 MB after (still over; the 300 shells keep their last 1,000 rows as cells, the rest of the memory is not found yet).
- C-T2 ring trim after 60 s with no client: `daemon_ring_shell_mb` over 1 MB, 9.1 MB at 64 shells. Built: 0 (0–5.3) after; the value moves between runs.
- C-D5 commit-graph and ref hash: `graph_read_ms` over 300 ms, 893 ms. Built: 661 ms after, not reached. The graph file is written in the background after a fetch, so the first read that the bench measures does not gain.
- C-D6 dirty mark only for writing tools: `diff_stats_300_expiry_spawns` over 100, 601. Built: 0 after.
- C-W2 shared ref file helpers: `create_spawns` over 8 or `delete_spawns` over 6, 8 and 10. Built: 7 and 6 after.
- C-W1 `checkout.workers`: checkout of `create_100k_ms` over 2,000 ms and a spike with 20% less. Not built: the gain of `create_100k_workers_ms` differs by run (8% to 22%), not reliably 20%.
- C-T3 shell spawn and resize with full history: `screen_resize_full_history_ms` 5.6 ms, under 8. Not built. The 5.6 ms is the tree after C-T1; the tree before reads 0.78 ms, and the paired runs give 7.4 ms (5.4–8.2) after, so the cold history made this row about 9 times slower and some runs pass 8 ms (see "Paired runs"); `shell_spawn_p95_ms` is 33.4 ms (14.8 ms in an earlier run of the same code), main 46.8 ms (26.2–69.7).
- C-T4 reader flag: `parse_scaling_300_mb_s` under 70% of `parse_scaling_8_mb_s`, 65.6 against 64.6 MB/s (101%) in the first runs. Not built.
- C-T6 Agents grid draws only for events of shown tasks: built, but `agents_grid_draws_per_event` did not move (0.945 to 0.93, over 0.05; `agents_grid_event_draw_ms` 15.7 to 11.8, over 1). Left: the cause is the sidebar's notify and the grid drawn uncached inside Root (see "Rows of the acceptance list"). The workspace panes part is not built.
- C-T7 selection paths: built the paths part. `term_select_draw_p95_ms` 11.5 to 6.7 ms (threshold 4 not reached). The lock and wake parts are not built.
- C-D2 diff scroll: built. `diff_scroll_100000_frame_p95_ms` 23.1 to 14.4 ms in this round (54.7 on `main`); the threshold 8.3 is not reached.
- C-D4 Changes list: built in part (one sort key a name, no tree build in list mode). `changes_update_20000_main_ms` 17.6 to 15.6 ms (5,423 on `main`). The bench does not change the list, so the gain is not seen. Left: the off-thread build.
- C-Z1 grammars: built. The daemon links the 11 indexed languages; `release.yml` and `perf.yml` build the daemon alone after the joint build. `daemon_binary_mb` 56.5 to 29.2, `syntax_grammars_mb` 42.7 to 16.5. The threshold of 2 MB cannot be reached while the index reads C#, C++, TypeScript and PHP. NOT tried yet in a release dry run: do it before the next release.
- C-Z2 not tried (needs a release-build time spike). C-Z3 not built (it changes all package scripts and needs a release dry run).
- C-E1 index answer from the last snapshot: `index_refresh_13x100k_ms` over 300 ms, 376 ms before and 213 ms after. Not built.
- C-K4 pinned terminals in memory: `hook_staged_50stages_p95_us` over 1,000, 1,184 us before. Not built. After the fixes the row reads 2,977 us (2,573–5,527) in snapshot 16 and 502 us (449–804) in snapshot 18; against the before jobs 2,205 and 735 us it is worse in the slow job and better in the fast one. The paired runs show it is the runner class and not the code: on equal runners 810 us before and 560 us after, and the before tree reads 2,731 to 6,251 us on the slower runners too (see "Paired runs").
- B-S7 Progress virtual list: built. `progress_frame_3000x50_ms` 6,278 to 29.2 ms, `progress_pulse_100_draw_p95_ms` 28,814 to 19.5 ms. Left: both are over one frame (16.7 ms).
- B-S8 running ring as its own view: not built. In gpui a notify of a child view marks its parents dirty too, so it would not help; the virtual list is the fix.
- C-S1 task list delta: `list_event_3000_ms` over 4 ms or `event_ui_3000_p95_us` over 1,000, 134 ms and 87,869 us. Built in part (unread count by a map, sort with a cached key): 36.7 ms and 7,295 us after, not reached. Left: the list delta.
- C-S2 terminal lists for open cards only: `start_300_agents_ms` over 500, 2,551 ms. Built in part (only the last task list of an event batch is applied): 1,106 ms after. Not built: fewer terminal list reads (it would change the card glyphs).
- C-S3 focus change draws motion views only: `focus_gain_draw_ms` over 16.7 ms, 20.9 ms before. Not built; the row reads 10.4 ms after.
- C-S4 virtual menu over 40 rows: `menu_open_200_draw_ms` over 8.3 ms, 41.3 ms. Built: 21.5 ms after, not reached.
- C-S5 fonts after the first frame: not built, `fonts_ms` 0.6 ms (threshold 10).
- C-E4 outline of the scope, background find: `editor_jump_1mb_ms` over 8.3 ms and `editor_find_type_1mb_ms` over 16.7 ms, 131.7 and 58.5 ms. Built: 48.4 ms after for the jump; the find row is 63.3 ms (57.1–69.1), not moved (the first answer of a 1 MB text is still a scan).
- C-E3 Files tab reads only the folders in view: `file_tree_refresh_50x5000_ms` over 8.3 ms, 15.7 ms before and 10.7 ms after in the first runs. Not built: marginal.
- Gate 2 with 300 terminals (`gate2_300_*`): `gate2_300_hidden_cpu_pct` 1.19, `gate2_300_hidden_draws_per_s` 0.09, `gate2_300_panes_frame_p99_ms` 24.2, `gate2_300_key_to_echo_p95_ms` 87.8, `gate2_300_key_to_glyph_p95_ms` 103.2 (the last two: see "Left").
- Package sizes (B-Z1): `dmg_mb` 19.85, `bundle_mb` 108.79, `windows_installer_mb` 16.98, `appimage_mb` 29.49, `linux_targz_mb` 32.11.
- Not built, under the threshold: C-T5 `parse_small_writes_mb_s` 32.1 against `parse_plain_mb_s` 47.0 (68%, threshold under 50%); C-D1 `diff_open_100000_draw_p95_ms` 9.4 ms (16.7); C-D3 `file_diff_repeat_ms` 0.014 (20); C-E2 `index_build_echo_p95_us` 39 (5,000); C-W3 `repos_list_40_ms` 0.006 (50); C-W4 `git_call_overhead_us` 169 (2,000); C-K1 `event_fanout_kib_per_s` 474 (1,024); C-K2 `task_list_get_5000_ms` 14.4 (20); C-K3 `usage_read_100mb_ms` 134 (200).

Left:

- Gate 2 key echo, found and fixed in this round: the first after runs gave `gate2_key_to_echo_p95_ms` about 90 ms (`main` in a control run: 1.1–3.2 ms). About 15 keys in 100 waited 40–150 ms. Cause: the scheduler change that skips the wake of a later timer (B-T7) also skipped it for a job due in the same ms as the first job, or when the first was already due, so an echo flush waited for the runner's own timeout. `Scheduler::insert` wakes in both cases now, with a regression test. After the fix (5 runs): `gate2_key_to_echo_p95_ms` 1.2–2.5 ms, `gate2_key_to_glyph_p95_ms` 20.7–22.3 ms, `gate2_300_key_to_echo_p95_ms` 1.2–2.7 ms, `gate2_300_key_to_glyph_p95_ms` 20.8–23.7 ms, `echo_agents_p95_ms` 0.18–0.22 ms.
- `gate2_show_latency_p95_ms` and `gate2_300_show_latency_p95_ms` give no sample (count 0). `main` on 2026-12-08 has none either.
- Rows still over their thresholds after the fixes (final medians): `progress_frame_3000x50_ms` 29.2 ms, `progress_pulse_100_draw_p95_ms` 19.5 ms, `list_event_3000_ms` 36.7 ms, `event_ui_3000_p95_us` 7,295 us, `start_300_agents_ms` 1,106 ms, `menu_open_200_draw_ms` 21.5 ms, `editor_jump_1mb_ms` 48.4 ms, `editor_find_type_1mb_ms` 63.3 ms, `daemon_busy_300_rss_mb` 2,787 MB, `graph_read_ms` 661 ms.
- Leftovers of B-S (Progress, sidebar) and B-D (diff, Changes): over one frame (16.7 ms) are `details_progress_100stages_frame_ms` 23.4 ms, `task_switch_seen_3000x50_draw_p50_ms` 20.5 ms and `click_task_row_1500_draw_p95_ms` 16.9 ms (just over); what is left in each is in "Rows of the acceptance list". `changes_pick_20000_draw_p95_ms` 13.7 ms and `diff_scroll_100000_frame_p95_ms` 14.4 ms are now inside one frame but over the 8.3 ms asked for.
- Daemon rows that read worse after: `changes_list_100k_ms` 200 to 244 ms is the runner (131 against 134 ms in the fast jobs, 271 against 244 ms in the slow ones); `daemon_idle_rss_mb` 14.7 to 19.2 MB has a cause by reading (see "Rows of the acceptance list"). `parse_scaling_8_mb_s` 128 to 97 MB/s (snapshot 18: 95) is worse than both before jobs (150 and 108 MB/s). Cause, by reading: since C-T1 each write goes through `Screen::advance`, which scans the bytes in pieces (`ScrollBound::piece`) before the parser reads them, one more pass over the output; not measured apart. `create_100k_ms` is 2,927 (1,143–3,610) before and 2,433 (2,389–5,052) after: no change.
- Run counts: the paired runs give 10 a side for the flows and gate 2 and 25 a side for the daemon, by turns. Packages have 5 builds a side on macOS; the Windows and Linux package sizes have no build of `main` (the before tree has no size script for them).
- Shots of the final tree (snapshot 20) against `main`: 752 the same, 64 with one-level pixel noise, 8 with a real difference. All 8 are the sidebar at 1024x720, with the current card at the top of the list or scrolled just into view: `code-yaml-light`, `editor-blame-light`, `editor-workspace-symbols-dark`, `send-back-long-light`, `terminal-selection-light`, `workspace-changes-comments-light`, `workspace-docs-rich-scrollbar-dark`, `workspace-terminal-review-light`. `main` differs from itself in the same way in 4 shots between two runs: `editor-blame-light`, `terminal-selection-light`, `workspace-changes-comments-light` (three of the 8) and `find-in-folder-menu-dark`. The 3 of the 8 are equal to the second `main` run pixel for pixel. So which shot shows which of the two states changes from run to run with the same code. The sidebar reveal code is the one of `main` again (`tree_lines.rs` has no change).

## Sixth round: scan before the release (T-0469, 2026-12-17)

A scan of `main` at `dc3c2531` before the release after v1.3.0. Three parts: the nightly check, one paired run, and the small fixes of Part C.

### The nightly check

The nightly Perf run was red every night. Runs read: 48861573952 (12-11), 49143528429 (12-13), 49373532526 (12-14), 49672751821 (12-15), 49820631501 (12-16).

- 12-11: the app job gave no artifact. 12-14: the app job was cancelled.
- The other nights: every row with a baseline failed when it was 20% worse than a baseline from one set of runs. The runners differ by up to 2 times: `task_init_2000_ms` was 167 / 135 / 314 / 133 over the four nights (baseline 164).
- App draw rows: the median ratio to the baseline over 96 rows was 1.00 (12-13), 1.10 (12-15), 1.13 (12-16). Rows that rose night by night:

| row | 12-13 | 12-15 | 12-16 | old baseline |
| --- | --- | --- | --- | --- |
| `gate2_key_to_echo_p95_ms` | 1.36 | 2.41 | 3.84 | 1.46 |
| `board_select_frame_p50_ms` | 9.23 | 12.38 | 15.47 | 8.62 |
| `progress_pulse_100_draw_p95_ms` | 20.2 | 26.2 | 29.2 | 21.6 |
| `terminal_key_to_echo_p95_ms` | 5.95 | 6.66 | 7.57 | 5.67 |
| `term_flood_draw_p95_ms` | 9.35 | 11.2 | 10.6 | 7.4 |
| `file_tree_5000_frame_p50_ms` | 6.5 | 10.6 | 8.8 | 7.25 |

What changed in the check:

- A row slower than its baseline is a warning (`slower than baseline (warning)`), not a failure. The run fails only on a gated target or a missing gated or required row.
- The summary starts with `perf-check: <n> failed, <m> warnings`.
- `scripts/perf-baseline.json` holds, for each of its 287 rows, the median of the nightly runs 49143528429, 49672751821 and 49820631501.
- The 12-16 data with the new check and baseline: 0 failed, 4 warnings.

### Paired runs

Five pairs of `perf.yml` runs. Before is `f5725e4f` (the tree of the 12-13 night); after is the final tree of this task (`main` at `dc3c2531` plus the fixes). The first three pairs were pushed together, then two more pairs together, because three pairs left the `diff_open_100000_*` rows open. Runs: before 49873007090, 49873045415, 49873076884, 49909707354, 49909719189; after 49873031832, 49873066536, 49873093692, 49909778269, 49909797026. Each value below is the median of one run's job; the last columns are the medians of the five.

The two rows that tell the runner speed:

| row | before, five runs | after, five runs | before | after |
| --- | --- | --- | --- | --- |
| `window_open_ms` (app) | 58.8 / 82.9 / 138.3 / 38.1 / 52.9 | 115.1 / 54.3 / 64.2 / 40.5 / 48.4 | 58.8 | 54.3 |
| `task_init_2000_ms` (daemon) | 307 / 191 / 135 / 162 / 134 | 181 / 170 / 167 / 306 / 134 | 162 | 170 |

So the two sides had runners of the same speed in the median, and each side had one slow app runner and one slow daemon runner.

| row | before, five runs | after, five runs | before | after | after / before |
| --- | --- | --- | --- | --- | --- |
| `gate2_key_to_echo_p95_ms` | 1.51 / 1.57 / 1.34 / 2.41 / 2.53 | 1.85 / 1.50 / 2.54 / 2.31 / 1.48 | 1.57 | 1.85 | 1.18 |
| `board_select_frame_p50_ms` | 11.4 / 11.6 / 11.0 / 14.2 / 11.9 | 12.0 / 12.8 / 11.6 / 11.5 / 11.8 | 11.6 | 11.8 | 1.02 |
| `progress_pulse_100_draw_p95_ms` | 25.8 / 23.5 / 20.4 / 24.2 / 21.8 | 24.6 / 22.6 / 21.0 / 24.7 / 22.1 | 23.5 | 22.6 | 0.96 |
| `terminal_key_to_echo_p95_ms` | 6.49 / 6.04 / 3.33 / 7.78 / 5.46 | 6.25 / 7.92 / 5.77 / 6.38 / 6.34 | 6.04 | 6.34 | 1.05 |
| `term_flood_draw_p95_ms` | 8.37 / 9.45 / 9.09 / 9.91 / 9.19 | 8.32 / 7.80 / 9.14 / 10.5 / 8.20 | 9.19 | 8.32 | 0.91 |
| `file_tree_5000_frame_p50_ms` | 7.97 / 8.05 / 6.42 / 8.53 / 7.81 | 7.85 / 8.78 / 6.51 / 9.26 / 6.60 | 7.97 | 7.85 | 0.98 |
| `board_frame_p95_ms` | 18.3 / 22.3 / 17.7 / 20.6 / 18.6 | 16.3 / 19.6 / 18.6 / 18.8 / 17.9 | 18.6 | 18.6 | 1.00 |
| `palette_key_draw_p95_ms` | 16.0 / 18.5 / 11.7 / 15.6 / 15.6 | 19.3 / 15.7 / 12.7 / 13.8 / 13.5 | 15.6 | 13.8 | 0.88 |
| `task_switch_seen_1000_draw_p50_ms` | 15.3 / 14.0 / 6.88 / 15.8 / 12.4 | 13.8 / 11.5 / 12.0 / 13.3 / 10.1 | 14.0 | 12.0 | 0.86 |
| `editor_type_50000_draw_p95_ms` | 18.7 / 19.8 / 16.1 / 16.8 / 20.0 | 19.7 / 19.3 / 18.0 / 17.0 / 15.7 | 18.7 | 18.0 | 0.96 |
| `diff_open_100000_del_draw_p50_ms` | 3.26 / 4.13 / 5.56 / 2.56 / 3.93 | 5.43 / 4.26 / 4.52 / 2.90 / 3.09 | 3.93 | 4.26 | 1.08 |
| `diff_open_100000_del_draw_p95_ms` | 5.84 / 6.96 / 7.06 / 4.55 / 7.40 | 12.7 / 7.16 / 11.2 / 4.68 / 5.29 | 6.96 | 7.16 | 1.03 |

Verdict: no row of the list is over 1.2, so no real loss since 12-13 is proven. The night-by-night rise of the table above was the runners: the before tree itself gives 1.34 to 2.53 ms for `gate2_key_to_echo_p95_ms` and 11.0 to 14.2 ms for `board_select_frame_p50_ms` in five runs of one night.

Rows outside the list whose five-run median is over 1.2. None is proven, each for the reason given; they stay on watch:

| row | before, five runs | after, five runs | after / before | why not proven |
| --- | --- | --- | --- | --- |
| `diff_open_100000_draw_p50_ms` | 3.24 / 4.55 / 4.74 / 2.97 / 2.53 | 8.27 / 4.64 / 3.50 / 2.59 / 4.66 | 1.43 | One frame a run. Without the slow runner (8.27) the two ranges are the same (2.5 to 4.7). The `_del_` rows of the same code are 1.08 and 1.03 |
| `diff_update_100000_main_ms` | 35.4 / 27.8 / 34.7 / 27.0 / 29.3 | 55.1 / 36.4 / 35.7 / 28.6 / 30.5 | 1.22 | 55.1 is the slow runner; the other four are 28.6 to 36.4 against 27.0 to 35.4 |
| `diff_hover_100000_frame_p95_ms` | 4.84 / 9.24 / 4.78 / 4.47 / 9.03 | 8.24 / 9.15 / 8.51 / 4.92 / 8.12 | 1.70 | Two states on both sides (about 4.7 and about 9); the nights gave 4.16 / 8.71 / 3.60 |
| `task_switch_unseen_3000x50_draw_p95_ms` | 44.8 / 51.5 / 44.0 / 49.0 / 46.7 | 74.8 / 50.4 / 56.8 / 65.7 / 60.3 | 1.29 | The slowest of a few frames. Its p50 is 26.2 before and 24.4 after, and the before tree gave 55.7 on the 12-13 night |
| `slow_shell_first_frame_ms` | 203 / 236 / 189 / 127 / 175 | 294 / 247 / 235 / 317 / 159 | 1.31 | Follows the runner (317 is the slow daemon runner); the nights gave 272 / 111 / 207 |
| `hook_p95_ms` and the other `hook_*` rows | 6.21 / 6.56 / 4.66 / 4.10 / 4.28 | 9.51 / 7.06 / 5.97 / 6.06 / 3.84 | 1.30 | Follow the daemon runner. The pair on equal runners (`task_init_2000_ms` 134 and 134) gives 4.28 and 3.84 |

The first row is the weakest "no": `diff_open_100000_draw_*` needs a look if it stays over 5 ms on the nights that follow.

Gated targets still fail from runner speed alone. Four of the ten runs were red for that reason only: before run 49873076884 (`first_frame_ms` 345, target 300), after run 49873031832 (`first_frame_ms` 317), after run 49873093692 (`table_background_cpu_pct` 1.1, target 1), after run 49909778269 (`slow_shell_first_frame_ms` 317 and `task_init_2000_ms` 306, target 300). So the nightly run is no longer red every night, but a slow runner can still turn it red. Not changed here: a looser target or a rerun rule is its own decision.

### What Part C changed

No bench row measures these paths, so they have tests and no number:

- A project settings page reads `.natamux.json` every 2 s only while Settings shows that project (it read for the life of the window).
- The sidebar skips the walk for the next label change time when its clock is already set (it walked every task line in each render).
- The All tasks header builds the label menu when the menu opens (it built it in each render).
- The marks of the word at the caret: the scan runs on the background executor on a shared copy of the text, the newest scan wins, and over 2,000 places show no marks.
- The side rows of a diff find the spacer of a deleted-only hunk with a running index (it scanned all blocks for each hunk). `diff_open_100000_del_draw_*` is the row above: no change proven.
- Go to File shares the task's file list (`Arc`) with the picker (it cloned up to 200,000 names at each open), and a deleted task drops its list.
- The phone page's task list reads with `tasks.scan` and builds the project names once (it cloned every task under the store lock every 5 s).

## Rollback speed (T-0353, 2026-11-20)

A rollback in the Changes tab took seconds, also for one file. Before the files go back, the daemon makes a snapshot commit for Undo. It was a commit of the whole worktree: `git add --all` on a new index, which reads and hashes every file. The snapshot now holds HEAD plus the picked files (`snapshot_paths`, `git update-index --add --remove -- <paths>`). The rollback also reads its change list without line counts.

One git step, by hand in a worktree of this repository (3,296 tracked files, warm disk, MacBook Pro):

| Step of the snapshot | Before | After |
| --- | --- | --- |
| Files into the throwaway index | 1.77 s (`git add --all`) | 0.01 s (one picked path) |

The time before grows with the size of the worktree; the time after grows only with the picked files. No bench row: the number is a git call, not app or daemon code.

## On the owner's Mac

Cargo does not run on the owner's Mac, so these use a built app: the installed one, or the `app-binary` artifact of a `rust.yml` run.

```sh
app=/Applications/Natamux.app/Contents/MacOS/natamux-app
for run in 1 2 3 4 5; do "$app" --bench-flows | tee -a flows.txt; done
for run in 1 2 3 4 5; do "$app" --smoke | tee -a smoke.txt; done
PROFILE=1 PROFILE_FILE=motion-sample.txt scripts/motion-cost.sh "$app" | tee motion.txt
python3 scripts/perf-check.py flows.txt smoke.txt motion.txt
```

- Quit Natamux first: `--smoke` starts its own daemon, and fails when one already runs for the data folder.
- `--bench-flows` uses only the fake daemon; it reads and writes no task of yours.
- The daemon numbers come from CI only.
- Bench runs: use a temporary `HOME`, e.g. `HOME=$(mktemp -d) "$app" --bench-flows`. The app saves its view state under `$HOME/Library/Application Support/Natamux`, also in a bench run, so a bench with the real `HOME` would overwrite the real app's view state.

### Numbers of 2026-11-11 (MacBook Pro M3 Pro, 120 Hz display)

One run of `--bench-flows` for each build: the CI-built release binaries of `main` (ddacf373) and of this branch, 200 fake tasks. Times in ms.

| Number (CI name) | main | branch |
|---|---|---|
| `board_frame_p50_ms` / `board_frame_p95_ms` | 39.8 / 41.1 | 12.1 / 17.3 |
| `palette_key_p50_ms` / `palette_key_p95_ms` (action to drawn) | 19.6 / 26.6 | 10.1 / 12.9 |
| `palette_key_draw_p50_ms` / `palette_key_draw_p95_ms` (frame alone) | – | 5.0 / 8.0 |
| `event_to_row_p50_ms` / `event_to_row_p95_ms` | 22.2 / 25.4 | 13.7 / 22.0 |
| `event_ui_p95_ms` | 0.98 | 0.63 |
| `task_switch_seen_p50_ms` / `task_switch_seen_p95_ms` | 15.9 / 21.3 | 14.7 / 17.1 |
| `task_switch_unseen_p50_ms` / `task_switch_unseen_p95_ms` | 12.3 / 18.2 | 12.2 / 14.0 |
| `diff_click_p50_ms` / `diff_click_p95_ms` | 10.4 / 18.2 | 12.2 / 14.2 |
| `resize_frame_p99_ms` | 19.3 | 17.0 |
| Frames over one refresh (of 240) | 23 | 9 |
| `app_rss_mb` | 240 | 196 |

Resize alone on the branch (`--bench-only resize`, 6 panes, 120 Hz, so one refresh is 8.33 ms), four runs:

- p50 is 8.33 ms in all four.
- p95 is 17.1, 17.3 and 17.3 ms, and p99 is 20.1, 18.6 and 19.1 ms, in three runs. Max is 20–60 ms.
- About 8% of the frames take two refreshes. In those three runs no frame gap is over 21 ms, except one 60 ms frame.
- The first run after the download was slower: p95 35.1, p99 41.7 ms, 128 of 943 frames over one refresh. It did not repeat.

So on this Mac a size step costs at most one extra 8.3 ms refresh. The CI numbers (p95 29–34, p99 36–44 ms at 60 Hz) come from the runner's virtual GPU.

- Profile on this Mac (`sample`, resize alone): about 16 ms of main-thread time per size step. NSWindow `setFrame` about 1 ms; the draw under `display_layer` about 7.5 ms (2.5 ms of it Metal waits); a second draw from the display link about 3 ms; about 4 ms in AppKit setting the mouse cursor again in each display cycle (`NSCursor set`, the accessibility pointer generator). This is likely this Mac's pointer settings. Not checked whether the app sets a cursor each frame.
- gpui restarts the CVDisplayLink on each size step: 162 short-lived display-link threads in 6 s.

Notes:

- Single runs. Read them as a direction, not as exact numbers.
- The main binary's bench forces a full window refresh before every measured frame (all flows and the board frame). The branch's does not. So every flow row and the board row compare a full-window draw on main with the draw of the changed views on the branch. Only `event_ui_p95_ms` (main-thread time) and `app_rss_mb` (`ps`) are measured the same way.

Start with a slow login shell on this Mac (`--smoke` of the app artifacts of main and of the branch, a temporary `HOME`, `$SHELL` a script that sleeps 3 s, 3 starts each): first data 3,488 / 3,069 / 3,095 ms on main, 271 / 278 / 306 ms on the branch. The first frame is the same (165–196 ms). With a plain zsh the two are within the noise: 260–378 ms on main, 304–389 ms on the branch. `perf.yml` now reports this as `slow_shell_first_data_ms`, gated at 1,000 ms.

Idle cost on this Mac (`scripts/motion-cost.sh` with a temporary `HOME`, CPU % with focus / in the background): the task table 1.5 / 0.7 on main and 2.0 / 0.7 on the branch; task T-0146 open, three runs of main and two of the branch, 2.0–2.3 / 0.6–0.7 on both, apart from one run of main with 5.0% and 9.7 draws a second in the background that did not repeat. So the idle cost did not change: the app draws about 2 times a second with focus and not at all in the background, on both. The work saved per draw of the sidebar and the details panel does not show at 2 draws a second.

The owner's installed app in real use (v1.0.24, up 30 hours, 964 task files, read with `ps` over 20 s on 2026-11-11): daemon 0.00% of a core and 23 MB, app 0.85% and 114 MB. So the periodic scan of the task folder (`check_folder`) costs nothing that shows, and the idle cost is already low before this round.

Resize, why no gpui change was made: a size step is about 16 ms of main-thread time on this Mac. The second draw of a step (display link, about 3 ms) is the part a gpui patch could remove; the rest is AppKit (cursor, about 4 ms), the first draw (7.5 ms) and `setFrame`. 13 ms is still over one 8.3 ms refresh, so the patch would not change which frames take two refreshes.

## Decisions from the numbers

The spec of T-0223 builds some steps only when a "before" number is over a threshold.

| Step | Threshold | Before | Decision |
|---|---|---|---|
| Board cap: Done and Cancelled show the newest 50 cards, "Show N more" | `board_frame_p95_ms` over 1 refresh | 199.1 ms | Built |
| Theme parse after the first frame | `themes_ms` over 5 ms | 6.0 ms | Not built: the selected theme must apply before the first frame, which needs a split of the theme load. 6 ms is small next to the 300 ms target |
| Log trim after the first frame | `log_trim_ms` over 5 ms | 0.0 ms | Not built |
| Daemon binds before the task load | `task_init_2000_ms` over 300 ms | 141.2 ms | Not built |
| Smaller history for parked terminals | app or daemon RSS over the draft target | daemon 724.9 MB, app 282.2 MB | Not built |
| Background task-file writer (P7) | `hook_p95_ms` over 5 ms with the lock per task | 14.9–16.5 ms after | Not built: the bench's hooks write no task file, so a writer would not change the number (see above) |
| Off-screen grid panes resize later | `resize_frame_p99_ms` over 1 refresh | 38.2 ms | Not built: all 6 panes of the measured grid are on screen, so the step would not change this number. The profile came in the second round (see below): the cost is in the draw of the window, not in the panes' grids |

The fourth round (T-0396) did the same. "Number" is the median of 10 runs before the step; one refresh is 16.7 ms.

| Step | Threshold | Number | Decision |
|---|---|---|---|
| C1: Files tree builds only the rows in view | `file_tree_5000_frame_p95_ms` over 16.7 ms | 395.1 ms | Built: 11.6 ms after |
| C1: Changes list builds only the rows in view | `changes_pick_2000_draw_p50_ms` over 16.7 ms | 5.9 ms | Not built |
| C2: pane header as a cached view | a spike cuts `term_grid_draw_p50_ms` by 0.5 ms | 0.06 ms | Not built: the row has no 0.5 ms to cut, and gpui does not reuse a cached view inside a parent that draws again |
| C3: a grid applies a size once it held for a frame | `resize_full_frame_p99_ms` more than 20% over `resize_frame_p99_ms` | 47.5 against 41.3 ms (+15%) | Not built |
| C4: the sidebar tree measures only the changed lines on a switch | `task_switch_seen_1000_draw_p50_ms` over 16.7 ms | 21.3 ms | Built: 20.5 ms after, inside the noise |
| C5: the folder pass reads the disk outside the store lock | `hook_folder_scan_stall_max_ms` over 5 ms | 60.7 ms | Built: the row is runner disk noise on both sides (see the fourth round) |
| C6: per key, no work over the whole file in the code view | `editor_type_50000_draw_p50_ms` over 16.7 ms | 29.9 ms | Built: 13.6 ms after |
| C7, step 1: a diff update edits the old parse tree | `diff_update_10000_main_ms` over 16.7 ms | 29.7 ms | Built: 29.9 ms after it alone |
| C7, step 2: diff and side rows on a background thread | still over 16.7 ms after step 1 | 29.9 ms | Built: 11.4 ms after |
| C8: a small chunk right after input is sent at once | `echo_split_p95_ms` over 4 ms | 6.8 ms | Built: 2.4 ms after |

## Follow-ups

- The 1,000-task switch cost (fourth round: `task_switch_seen_1000_draw_p50_ms` 20 ms against 13 ms with 200 tasks) is found (T-0438): a switch built the whole sidebar tree model (the grouping of every task) and the snapshot of every task's row, for two lines that change. A switch now patches the tree (`TreeModel::patch`, `tree_patch.rs`) and the snapshot (`tree_snapshot.rs`). The row is 13.0 ms (9.1-16.7) in snapshot 16 and 10.4 ms (8.6-12.0) in snapshot 18, against 17.4 ms on `main`; with 200 tasks it is 7.9 and 7.7 ms. The ratio that counts is in "Paired runs" of the fifth round (1.74 times, over the 1.3 asked for). Left in a switch: `groups.clone()` and `TreeModel::from_groups` (see "Rows of the acceptance list").
- From the fourth round, still open: `terminal_key_to_glyph_p95_ms` in the flows (27 ms against the 25 ms target); the code view still counts the lines of the whole text for the gutter width and copies the text for a layout on each key (`text_view/text_input.rs`), about 0.5 ms each at 50,000 lines; the draft path copies the text about three times per key.

- Reuse of a running daemon (T-0221 finding 1.2): not done. It is a start-error point, not speed. A running daemon may come from another app version, and a reused one would not stop with the app.
- After P3, a task file edited by hand outside the daemon shows in the app within the 60 s fallback read, not at the next task event.
- The daemon no longer waits for the login-shell PATH: it binds and serves the task list at once. The PATH sits in a process-wide cell (`natamux-core/src/login_path.rs`; no `set_var` after threads run). Only a spawn of a program (shells and agents, git, gh, `check` commands, one-shot agents) waits for it, at most 15 s, then keeps the inherited PATH. The app polls the daemon health and the login shell every 5 ms (was 20).
- No number yet shows first data with a slow login shell. `--smoke` with a slow `$SHELL` only reports the first frame.
- `event_ui_p95_ms` (0.95–1.02 ms) is the task changes. Tasks held as `Arc<Task>`, and a tree that changes only the moved rows, are the next steps.
- `resize_frame_p99_ms` (38–44 ms in every CI run): on the owner's Mac the resize is fine (numbers in "Numbers of 2026-11-11"); the CI p99 comes from the virtual machine, so no fix is needed. A profile of the resize alone (`natamux-app --bench-only resize --bench-repeat 15` under macOS `sample`, 30 s, `resize-sample.txt` in the `perf-app` artifact, run [42972562275](https://github.com/lenhatthanh20/natamux/actions/runs/42972562275); 3,789 frames, p95 33.9, p99 44.0, max 131 ms):
  - The main thread is busy 16% of the time: about 5 ms of work per size step, far under one refresh.
  - gpui draws the window twice per size step: in `display_layer` (the Core Animation commit AppKit runs inside the resize, 1,937 samples) and in the display-link step (1,007 samples).
  - Metal work for the new size is 20% of busy time: `waitUntilScheduled`, a blocking wait (313 samples), `nextDrawable` with a new IOSurface and texture (295), `setDrawableSize` (62). All of the blocking wait is in the `display_layer` draw. This is the likely cause of the missed refreshes: a blocking wait added to a 3 ms draw, on a CI virtual GPU. It is in gpui and macOS, not app code.
  - App views are about half of busy time: the 6 terminal panes 42% of the draw (grid element about 330 samples, pane header about 235, the rest layout); the sidebar 20% (the workspace tree builds its row data again: `row_texts` 94, `add_task` 115); bars 3%. The terminal grid resize itself (`Term::resize`) is not visible.
  - Possible next steps, not a need: one draw per size step in the gpui fork; keep the sidebar tree's row data when only the size changed; pane headers that do not measure text again.
- The task switch path is synchronous. Its number (`task_switch_seen_p95_ms`, 26–33 ms) is one vsync wait plus one draw.
- In the bench with no stages, a hook takes the global store lock once to read (was 3 takes) and once more only when it writes; in the daemon the lane lookup and the session take it more (`hook_staged_*`). A throttled activity bump takes no write lock. The lookup by working directory no longer allocates per task. A hook clones the task 1 to 4 times (was 3 to 5).
- `hook_p50_ms` / `hook_p95_ms` did not move: 4.2 / 21.8 ms in run 42972562275, the same run as the resize profile. So the store lock was not the cause. The bench runs 30 threads on a 4-core runner, so its p95 is the scheduler. Where the 4 ms of a hook go is not known; it needs a profile of the daemon bench on Linux.
- Per hook, under the one store lock, a hook that logs an event (2 of the bench's 4) writes the task file (YAML, tmp file, rename, stat), appends a log line and commits one SQLite transaction; no fsync. `resolve_steps` (`natamux-proto`) copied the whole stage catalog on each event. Since T-0438 it borrows the catalog and copies only the stages a task names, and the daemon keeps the resolved steps per (settings version of the project, the task's stage list) in `StepMemo` (`tasks/step_memo.rs`), so a hook resolves nothing when both are the same. No row isolates it; `hook_staged_50stages_p95_us` (see above) is the nearest. Read `hook_single_*` for the work and `hook_paced_*` for the wait.
- `hook_paced_p95_ms` was 5.4 ms in one CI run and 157 ms in the next, with p50 at 0.32 ms both times: about 60 of 1,200 hooks waited, so one or two stalls of about 150 ms under the store lock. By reading, the likely cause is the SQLite WAL auto-checkpoint (default 1,000 pages, `task_index.rs` `open`): it runs inside the commit that passes the limit and fsyncs the WAL and the database file. The tmp-file rename over an existing task file (`write_atomic`, ext4 forces the new data out) is a second candidate. Tried and dropped: with `wal_autocheckpoint=0`, a passive checkpoint from a worker thread after every 64 commits, and no index commit for an activity-only change, the next run was not better (paced p95 57.7 ms with 65 hooks over 50 ms, and one hook from ONE thread took 34 ms). So the stall is disk I/O of the runner on the task file write, not the checkpoint and not queueing; the two changes were not kept.
- New bench numbers `hook_paced_max_ms`, `hook_paced_over_50`, `hook_single_max_ms`, `hook_single_over_50`. A stall with one thread too means disk I/O; only with 30 threads, queueing behind one slow commit. A max near 100-150 ms with 1 to 3 hooks over 50 ms confirms a checkpoint-sized stall.
- `check_folder` listed the task folder under the global lock every 2 s. Since T-0396 the folder and the file times are read outside the lock (`natamux-store/src/task_sync_scan.rs`), and `hook_folder_scan_stall_max_ms` runs hooks next to it.
- `BYTES_PER_CELL` was 16 (the xterm.js cell) and is now 24, the size of the alacritty cell; a test in `natamux-screen` keeps it true. Not measured in the bench.
- The palette flow has 5 runs, so its p95 is the slowest run. More runs would make it steadier.
- A real-socket echo bench is still needed to show `TCP_NODELAY`: the echo rows of this round (`echo_flood_300_p95_us`, `echo_split_p95_ms`, `echo_flood_p95_ms`) send the key with `service.input` in the same process, so no socket, no Nagle wait and no wire time is in them. The app's `terminal_key_to_echo_p95_ms` and `gate2_key_to_echo_p95_ms` use the real socket, but with the app in the loop.
- Terminal parse speed fell with the cold history (C-T1): `parse_plain_mb_s` 135.7 to 71.0 MB/s on equal runners (see "Paired runs" of the fifth round). Next step: a fast path in `ScrollBound::piece` for runs of plain bytes, and a profile of the cold row push on Linux.
