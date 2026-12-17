#!/usr/bin/env python3
"""Checks the perf numbers of a perf.yml run against their targets and the baseline (docs/perf.md).

Usage: perf-check.py [--baseline FILE] [--medians FILE] OUTPUT...

OUTPUT    text files with the numbers, one run per line. A line is a JSON object, or
          `<name>: {json}` (--bench-flows, daemon_bench), or `<name>: key=value ...` (--smoke,
          motion-cost.sh). Other lines are skipped, so a whole log can be passed.
--baseline  the baseline numbers (default scripts/perf-baseline.json); null: no baseline yet.
--medians   also write the medians as JSON, to fill the baseline from a run.

Each number is the median of its runs. It fails when a gated number is over its target, or when a
gated or REQUIRED number is missing. A number that is worse than its baseline by more than
max(20%, 0.5 ms; the 0.5 ms only for `_ms` rows) is a warning: runners differ by up to 2 times, so
one run cannot prove a loss (docs/perf.md, "Paired runs"). Lower is better unless the name is in
HIGHER_IS_BETTER. A `_ok` flag counts as 1 (true) or 0 (false). Prints a markdown table for the job
summary.
"""

import argparse
import json
import pathlib
import statistics
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
WORSE_SHARE = 0.20
# The least a `_ms` row must move to count as worse: below it a run's noise decides.
WORSE_FLOOR_MS = 0.5
# One refresh of a 60 Hz display, as the CI runner's.
REFRESH_MS = 16.7
SLOWER = "slower than baseline (warning)"

# name: (target, gated). Not gated: shown, never fails, as no CI run meets it yet (docs/perf.md).
# Targets: T-0221 report "Targets" and docs/plan-rust-migration.md.
TARGETS = {
    "first_frame_ms": (300, True),
    "first_data_ms": (1000, True),
    "slow_shell_first_frame_ms": (300, True),
    "slow_shell_first_data_ms": (1000, True),
    "task_switch_seen_p95_ms": (REFRESH_MS, False),
    "task_switch_unseen_draw_p95_ms": (300, True),
    "event_to_row_p95_ms": (50, True),
    "event_ui_p95_ms": (1, False),
    "diff_click_draw_p95_ms": (100, True),
    "palette_key_draw_p95_ms": (REFRESH_MS, False),
    "resize_frame_p99_ms": (REFRESH_MS, False),
    "board_frame_p95_ms": (REFRESH_MS, False),
    "app_rss_mb": (800, True),
    "daemon_busy_rss_mb": (1024, True),
    "task_init_2000_ms": (300, True),
    "hook_p95_ms": (5, False),
    "hook_paced_p95_ms": (5, False),
    "echo_flood_p95_ms": (10, True),
    "echo_agents_p95_ms": (5, True),
    "restore_snapshot_ms": (50, True),
    # The report's 0.5% and 1% are not met on CI: the gate is the T-0223 "after" + 20%.
    "table_background_cpu_pct": (1.0, True),
    "table_focus_cpu_pct": (2.5, True),
    "table_background_draws": (0.2, True),
}
HIGHER_IS_BETTER = set()
# Whole-action rows hold a wait for the display's next refresh: shown, never gated, and not
# compared with the baseline. Their `_draw` rows are the gate (A0.4). `event_to_row` has no draw row.
WHOLE_ACTION = {"task_switch_unseen_p95_ms", "diff_click_p95_ms", "palette_key_p95_ms"}
# Shown with no target and no baseline until a few CI runs show what they hold.
REPORTED = {"term_draws_per_wake", "term_flood_frame_p95_ms"} | WHOLE_ACTION
# daemon_bench (memory per shell, hooks on the daemon's wiring) and terminal_bench.
REPORTED |= {
    "daemon_idle_30_shells_rss_mb",
    "daemon_idle_shell_kib",
    "daemon_busy_grown_mb",
    "daemon_busy_shell_mb",
    "hook_staged_single_p50_ms",
    "hook_staged_paced_p95_ms",
    "hook_staged_paced_max_ms",
    "parse_plain_mb_s",
    "parse_sgr_mb_s",
}
REPORTED |= {
    f"{case}_{what}"
    for case in ("flood", "tui")
    for what in ("frames_per_s", "bytes_per_frame", "wire_over_raw")
}
REPORTED |= {
    f"snapshot_{cols}_{style}_{what}"
    for cols in (80, 120, 200)
    for style in ("plain", "sgr")
    for what in ("bytes", "serialize_ms")
}
# The app: terminal flows, start steps, memory, idle cost, binary sizes and gate 2.
REPORTED |= {
    f"terminal_key{case}_to_{what}_p95_ms" for case in ("", "_flood") for what in ("glyph", "echo")
}
REPORTED |= {
    "app_rss_per_terminal_mb",
    "app_rss_per_hidden_terminal_mb",
    "app_rss_per_empty_terminal_mb",
    "app_rss_per_hidden_empty_terminal_mb",
    "app_rss_smoke_mb",
    "keymap_ms",
    "menus_ms",
    "window_open_ms",
    "first_draw_ms",
    "table_focus_draws",
    "task_focus_cpu_pct",
    "task_background_cpu_pct",
    "task_focus_draws",
    "task_background_draws",
    "app_binary_mb",
    "daemon_binary_mb",
    "cli_binary_mb",
    "gate2_key_to_glyph_p95_ms",
    "gate2_key_to_echo_p95_ms",
    "gate2_hidden_draws_per_s",
    "gate2_hidden_cpu_pct",
    "gate2_panes_frame_p99_ms",
}
# T-0396 part A: draw times (frame start to the end of its draw), the full-history resize, the
# board key, the 1,000-task switch (perf.yml "Task switch with 1,000 tasks"), and the daemon's scan,
# changes list and split echo.
REPORTED |= {
    f"{flow}_{what}_ms"
    for flow in (
        "term_flood_draw",
        "term_grid_draw",
        "editor_type_5000_draw",
        "editor_type_50000",
        "editor_type_50000_draw",
        "diff_open_10000_draw",
        "changes_pick_2000_draw",
        "file_tree_5000_frame",
        "resize_full_frame",
        "board_select_frame",
        "task_switch_seen_1000",
        "task_switch_seen_1000_draw",
        "task_switch_unseen_1000",
        "task_switch_unseen_1000_draw",
    )
    for what in ("p50", "p95")
}
REPORTED |= {
    "diff_update_10000_main_ms",
    "resize_full_frame_p99_ms",
    "hook_folder_scan_stall_max_ms",
    "changes_list_ms",
    "echo_split_p95_ms",
}
HIGHER_IS_BETTER |= {"parse_plain_mb_s", "parse_sgr_mb_s"}

# T-0438 part A: the owner's scale (300 terminals, 100,000 files, 3,000 tasks, a 100,000-line diff)
# and the package sizes. `_us` rows are microseconds, `_kib` KiB.
EXISTING = set(REPORTED)
NEW = {
    # A1 terminals, daemon
    "shells_open_100_ms",
    "shells_open_300_ms",
    "shell_spawn_p95_ms",
    "daemon_idle_300_rss_mb",
    "daemon_busy_300_rss_mb",
    "daemon_fds_300",
    "close_all_64_ms",
    "close_all_300_ms",
    "parse_scaling_8_mb_s",
    "parse_scaling_64_mb_s",
    "parse_scaling_300_mb_s",
    "timer_latency_300_p99_ms",
    "echo_flood_300_p95_us",
    "echo_while_attach_burst_p95_us",
    "reattach_idle_100_ms",
    "daemon_cpu_300_unwatched_pct",
    "screen_resize_full_history_ms",
    "parse_small_writes_mb_s",
    "daemon_ring_shell_mb",
    # A2 terminals, app
    "term_tui_spinner_draw_p95_ms",
    "term_wide_draw_p95_ms",
    "term_scroll_draw_p95_ms",
    "term_find_stall_max_ms",
    "term_select_draw_p95_ms",
    "agents_grid_event_draw_ms",
    "agents_grid_draws_per_event",
    "term_parse_app_mb_s",
    "gate2_300_key_to_glyph_p95_ms",
    "gate2_300_key_to_echo_p95_ms",
    "gate2_300_hidden_draws_per_s",
    "gate2_300_hidden_cpu_pct",
    "gate2_300_panes_frame_p99_ms",
    # A3 diff and Changes
    "changes_list_100k_ms",
    "changes_list_20000_ms",
    "changes_get_20000_ms",
    "file_diff_20000_ms",
    "file_diff_repeat_ms",
    "changes_pick_20000_draw_p50_ms",
    "changes_pick_20000_draw_p95_ms",
    "changes_caret_20000_draw_ms",
    "changes_update_20000_main_ms",
    "diff_open_100000_ms",
    "diff_open_100000_draw_p50_ms",
    "diff_open_100000_draw_p95_ms",
    "diff_scroll_100000_frame_p95_ms",
    "diff_hover_100000_frame_p95_ms",
    "diff_update_100000_main_ms",
    "graph_read_ms",
    # A4 editor and index
    "index_build_100k_ms",
    "index_build_100k_ok",
    "index_build_peak_rss_mb",
    "index_open_from_disk_ms",
    "index_refresh_13x100k_ms",
    "index_definitions_p95_us",
    "index_search_p95_us",
    "index_build_echo_p95_us",
    "index_all_start_ms",
    "find_in_files_100k_ms",
    "file_names_100k_ms",
    "go_to_file_key_100k_p95_ms",
    "file_tree_refresh_50x5000_ms",
    "editor_jump_1mb_ms",
    "editor_hover_50000_ms",
    "editor_find_type_1mb_ms",
    "editor_hold_key_50000_frame_p95_ms",
    # A5 worktrees
    "create_100k_ms",
    "create_100k_fetch_ms",
    "create_100k_checkout_ms",
    "create_burst_20_ms",
    "create_spawns",
    "task_delete_100k_ms",
    "delete_spawns",
    "task_create_5000_ms",
    "task_delete_5000_ms",
    "diff_stats_300_cold_ms",
    "diff_stats_300_expiry_spawns",
    "repos_list_40_ms",
    "git_call_overhead_us",
    # A6 data and app shell
    "task_switch_seen_3000x50_draw_p50_ms",
    "tree_build_3000x50_ms",
    "event_ui_3000_p95_us",
    "list_event_3000_ms",
    "sidebar_key_move_3000_ms",
    "progress_frame_3000x50_ms",
    "details_progress_100stages_frame_ms",
    "progress_pulse_100_draw_p95_ms",
    "first_data_3000_ms",
    "start_300_agents_ms",
    "hook_staged_50stages_p95_us",
    "hook_cwd_lookup_5000_p95_us",
    "apply_event_alloc_kib",
    "event_fanout_kib_per_s",
    "task_list_get_5000_ms",
    "start_agent_5000_ms",
    "pr_watch_burst_processes",
    "usage_read_100mb_ms",
    # A7 feel and size
    "click_task_row_1500_draw_p95_ms",
    "hover_diff_hunk_draw_p95_ms",
    "anim_running_30_draw_p95_ms",
    "scroll_sidebar_1500_frame_p95_ms",
    "blur_sidebar_600_frame_p95_ms",
    "focus_gain_draw_ms",
    "menu_open_200_draw_ms",
    "reconnect_grid_6_draws",
    "bundle_mb",
    "dmg_mb",
    "windows_installer_mb",
    "linux_targz_mb",
    "appimage_mb",
    "syntax_grammars_mb",
}
REPORTED |= NEW
# Rows of the plan that no bench emits yet. Not REQUIRED, or every run would fail; move one into NEW
# when its bench is built. Gate 2 has no show sample on CI: its report writes null.
NOT_BUILT = {"gate2_show_latency_p95_ms", "gate2_300_show_latency_p95_ms"}
REPORTED |= NOT_BUILT
# Rows the benches print that no gate or plan row names: shown, never fail.
FLOWS_MORE = (
    "task_switch_unseen_3000x50_draw",
    "term_flood_draw",
    "term_grid_draw",
    "term_tui_spinner_draw",
    "term_wide_draw",
    "term_scroll_draw",
    "term_select_draw",
    "diff_open_100000_del_draw",
    "changes_pick_20000_tree_draw",
    "go_to_file_key_100k_draw",
    "go_to_file_key_100k",
    "sidebar_key_move_3000_draw",
    "editor_jump_1mb_draw",
    "editor_find_type_1mb_draw",
    "click_task_row_1500_draw",
    "hover_diff_hunk_draw",
    "anim_running_30_draw",
    "scroll_sidebar_1500_frame",
    "blur_sidebar_600_frame",
    "progress_pulse_100_draw",
)
REPORTED |= {f"{flow}_{what}_ms" for flow in FLOWS_MORE for what in ("p50", "p95", "max")}
REPORTED |= {
    "app_rss_peak_mb",
    "refresh_ms",
    "event_draws_per_event",
    "term_wide_cols",
    "term_wide_rows",
    "term_find_matches",
    "diff_open_100000_del_ms",
    "editor_jump_1mb_ms",
    "editor_find_type_1mb_ms",
    "find_in_files_regex_100k_ms",
    "changes_fresh_20000_ms",
    "index_files",
    "index_worktrees",
    "index_refresh_ok",
    "index_store_mb",
    "index_build_echo_build_ms",
    "create_100k_workers_ms",
}
REPORTED |= {
    f"tasks300_{what}" for what in ("focus_cpu_pct", "background_cpu_pct", "focus_draws", "background_draws")
}
HIGHER_IS_BETTER |= {
    "parse_scaling_8_mb_s",
    "parse_scaling_64_mb_s",
    "parse_scaling_300_mb_s",
    "parse_small_writes_mb_s",
    "term_parse_app_mb_s",
    "index_build_100k_ok",
}
# A missing number fails the run (a bench that did not run must not pass as no data).
REQUIRED = (set(TARGETS) | EXISTING | NEW) - NOT_BUILT


def parse_line(line):
    """The numbers of one line, or {} when it holds none."""
    text = line.strip()
    if text.startswith("{"):
        body = text
    else:
        _, colon, body = text.partition(": ")
        if not colon:
            return {}
        body = body.strip()
    if body.startswith("{"):
        try:
            data = json.loads(body)
        except ValueError:
            return {}
        if not isinstance(data, dict):
            return {}
        return {
            key: float(value)
            for key, value in data.items()
            if isinstance(value, (int, float)) and (not isinstance(value, bool) or key.endswith("_ok"))
        }
    numbers = {}
    for token in body.split():
        key, equals, value = token.partition("=")
        if not equals:
            return {}
        try:
            numbers[key] = float(value)
        except ValueError:
            # `first_data_ms=none`: not measured in this run.
            pass
    return numbers


def collect(texts):
    """Every run of every number, from the texts of the output files."""
    runs = {}
    for text in texts:
        for line in text.splitlines():
            for key, value in parse_line(line).items():
                runs.setdefault(key, []).append(value)
    return runs


def worse_than(value, baseline, higher, name=""):
    room = baseline * WORSE_SHARE
    if name.endswith("_ms"):
        room = max(room, WORSE_FLOOR_MS)
    if higher:
        return value < baseline - room
    return value > baseline + room


def over(value, target, higher):
    return value < target if higher else value > target


def check(runs, baseline):
    """Rows of (name, median, runs, target, baseline, result, failed), sorted by name."""
    rows = []
    for name in sorted(set(runs) | set(TARGETS) | set(baseline) | REPORTED | REQUIRED):
        values = runs.get(name, [])
        target, gated = TARGETS.get(name, (None, False))
        base = None if name in WHOLE_ACTION else baseline.get(name)
        higher = name in HIGHER_IS_BETTER
        if not values:
            failed = gated or name in REQUIRED
            result = "missing" if failed else "no data"
            rows.append((name, None, 0, target, base, result, failed))
            continue
        median = statistics.median(values)
        problems = []
        failed = False
        if target is not None and over(median, target, higher):
            problems.append("over target" if gated else "over target (not gated yet)")
            failed = gated
        if base is not None and worse_than(median, base, higher, name):
            problems.append(SLOWER)
        result = ", ".join(problems) or "ok"
        rows.append((name, median, len(values), target, base, result, failed))
    return rows


def number(value):
    if value is None:
        return "-"
    return f"{value:.2f}".rstrip("0").rstrip(".")


def table(rows):
    lines = [
        "| measure | median | runs | target | baseline | result |",
        "|---|---|---|---|---|---|",
    ]
    for name, median, count, target, base, result, failed in rows:
        mark = "**FAIL** " if failed else ""
        lines.append(
            f"| {name} | {number(median)} | {count} | {number(target)} | {number(base)} "
            f"| {mark}{result} |"
        )
    return "\n".join(lines)


def main(argv):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--baseline", default=str(ROOT / "scripts" / "perf-baseline.json"))
    parser.add_argument("--medians")
    parser.add_argument("outputs", nargs="+")
    args = parser.parse_args(argv)
    baseline = json.loads(pathlib.Path(args.baseline).read_text())
    texts = [pathlib.Path(path).read_text(errors="replace") for path in args.outputs]
    runs = collect(texts)
    rows = check(runs, baseline)
    failed = [row[0] for row in rows if row[6]]
    warnings = sum(1 for row in rows if SLOWER in row[5])
    print(f"perf-check: {len(failed)} failed, {warnings} warnings\n")
    print("### Perf check\n")
    print(table(rows))
    if args.medians:
        medians = {name: statistics.median(values) for name, values in sorted(runs.items())}
        pathlib.Path(args.medians).write_text(json.dumps(medians, indent=2) + "\n")
    if failed:
        print(f"\nperf-check: failed: {', '.join(failed)}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
