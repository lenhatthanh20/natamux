#!/usr/bin/env python3
"""Tests of perf-check.py. Run: python3 scripts/perf-check.test.py"""

import contextlib
import importlib.util
import io
import json
import pathlib
import tempfile
import unittest

spec = importlib.util.spec_from_file_location(
    "perf_check", pathlib.Path(__file__).with_name("perf-check.py")
)
perf = importlib.util.module_from_spec(spec)
spec.loader.exec_module(perf)


def failed(rows):
    return [row[0] for row in rows if row[6]]


def result(rows, name):
    return next(row[5] for row in rows if row[0] == name)


class Lines(unittest.TestCase):
    def test_reads_every_output_kind(self):
        self.assertEqual(perf.parse_line('{"a": 1, "b": 2.5}'), {"a": 1.0, "b": 2.5})
        self.assertEqual(
            perf.parse_line('flow_bench: {"diff_click_p95_ms": 12.5, "tasks": 200}'),
            {"diff_click_p95_ms": 12.5, "tasks": 200.0},
        )
        self.assertEqual(
            perf.parse_line("smoke: first_frame_ms=120.5 first_data_ms=none fonts_ms=3.0"),
            {"first_frame_ms": 120.5, "fonts_ms": 3.0},
        )

    def test_skips_lines_without_numbers(self):
        for line in [
            "",
            "smoke: ok",
            'smoke: typed "abc" into the text box',
            "flow_bench: report /tmp/perf-1.json",
            "draws 3 active true",
            "test result: ok. 1 passed; 0 failed",
            "daemon_bench: {not json",
            '{"flag": true, "name": "x"}',
        ]:
            self.assertEqual(perf.parse_line(line), {}, line)

    def test_collects_the_runs_of_each_number(self):
        runs = perf.collect(['flow_bench: {"x": 1}\nflow_bench: {"x": 3}\n', "smoke: x=2"])
        self.assertEqual(runs, {"x": [1.0, 3.0, 2.0]})


class Check(unittest.TestCase):
    def setUp(self):
        self.targets = perf.TARGETS
        self.required = perf.REQUIRED
        perf.TARGETS = {"gated_ms": (100, True), "shown_ms": (10, False)}
        perf.REQUIRED = set()

    def tearDown(self):
        perf.TARGETS = self.targets
        perf.REQUIRED = self.required

    def test_within_target_and_baseline_passes(self):
        rows = perf.check({"gated_ms": [50, 90, 200], "shown_ms": [5]}, {"gated_ms": 80})
        self.assertEqual(failed(rows), [])
        self.assertEqual(result(rows, "gated_ms"), "ok")

    def test_over_a_gated_target_fails(self):
        rows = perf.check({"gated_ms": [150, 120, 90], "shown_ms": [5]}, {})
        self.assertEqual(failed(rows), ["gated_ms"])
        self.assertEqual(result(rows, "gated_ms"), "over target")

    def test_over_a_target_that_is_not_gated_only_shows(self):
        rows = perf.check({"gated_ms": [1], "shown_ms": [20, 30, 40]}, {})
        self.assertEqual(failed(rows), [])
        self.assertEqual(result(rows, "shown_ms"), "over target (not gated yet)")

    def test_more_than_20_percent_worse_than_the_baseline_only_warns(self):
        rows = perf.check({"gated_ms": [61], "shown_ms": [5], "other": [13]}, {"gated_ms": 50, "other": 10})
        self.assertEqual(failed(rows), [])
        self.assertEqual(result(rows, "gated_ms"), "slower than baseline (warning)")
        self.assertEqual(result(rows, "other"), "slower than baseline (warning)")
        rows = perf.check({"gated_ms": [60], "shown_ms": [5], "other": [12]}, {"gated_ms": 50, "other": 10})
        self.assertEqual(result(rows, "gated_ms"), "ok")
        self.assertEqual(result(rows, "other"), "ok")

    def test_50_percent_worse_than_the_baseline_passes_and_a_gated_target_still_fails(self):
        rows = perf.check({"gated_ms": [75], "shown_ms": [5]}, {"gated_ms": 50})
        self.assertEqual(failed(rows), [])
        self.assertEqual(result(rows, "gated_ms"), "slower than baseline (warning)")
        rows = perf.check({"gated_ms": [150], "shown_ms": [5]}, {"gated_ms": 50})
        self.assertEqual(failed(rows), ["gated_ms"])
        self.assertEqual(result(rows, "gated_ms"), "over target, slower than baseline (warning)")

    def test_a_null_baseline_checks_nothing(self):
        rows = perf.check({"gated_ms": [99], "shown_ms": [9]}, {"gated_ms": None})
        self.assertEqual(failed(rows), [])

    def test_higher_is_better_turns_the_checks_around(self):
        perf.HIGHER_IS_BETTER.add("gated_ms")
        try:
            rows = perf.check({"gated_ms": [79], "shown_ms": [1]}, {"gated_ms": 120})
            self.assertEqual(result(rows, "gated_ms"), "over target, slower than baseline (warning)")
            rows = perf.check({"gated_ms": [150], "shown_ms": [1]}, {"gated_ms": 120})
            self.assertEqual(failed(rows), [])
        finally:
            perf.HIGHER_IS_BETTER.discard("gated_ms")

    def test_a_reported_number_shows_and_never_fails(self):
        rows = perf.check({"gated_ms": [1], "shown_ms": [1]}, {})
        self.assertEqual(failed(rows), [])
        self.assertEqual(result(rows, "term_draws_per_wake"), "no data")
        rows = perf.check({"gated_ms": [1], "shown_ms": [1], "term_draws_per_wake": [900]}, {})
        self.assertEqual(failed(rows), [])
        self.assertEqual(result(rows, "term_draws_per_wake"), "ok")

    def test_the_daemon_bench_rows_are_reported_and_a_slower_parse_is_worse(self):
        line = 'terminal_bench: {"parse_sgr_mb_s": 80.5, "flood_frames_per_s": 60, "snapshot_200_sgr_bytes": 9}'
        numbers = perf.parse_line(line)
        self.assertEqual(
            numbers, {"parse_sgr_mb_s": 80.5, "flood_frames_per_s": 60.0, "snapshot_200_sgr_bytes": 9.0}
        )
        staged = {"hook_staged_single_p50_ms", "hook_staged_paced_p95_ms", "hook_staged_paced_max_ms"}
        shells = {
            "daemon_idle_30_shells_rss_mb",
            "daemon_idle_shell_kib",
            "daemon_busy_grown_mb",
            "daemon_busy_shell_mb",
        }
        self.assertTrue(set(numbers) | staged | shells <= perf.REPORTED)
        self.assertNotIn("flood_frames_per_s", perf.HIGHER_IS_BETTER)
        rows = perf.check({"gated_ms": [1], "shown_ms": [1]}, {})
        self.assertEqual(failed(rows), [])
        self.assertEqual(result(rows, "tui_wire_over_raw"), "no data")
        rows = perf.check({"gated_ms": [1], "shown_ms": [1], "parse_sgr_mb_s": [70]}, {"parse_sgr_mb_s": 100})
        self.assertEqual(failed(rows), [])
        self.assertEqual(result(rows, "parse_sgr_mb_s"), "slower than baseline (warning)")
        rows = perf.check({"gated_ms": [1], "shown_ms": [1], "parse_sgr_mb_s": [130]}, {"parse_sgr_mb_s": 100})
        self.assertEqual(failed(rows), [])

    def test_the_app_rows_are_reported_and_read_from_their_lines(self):
        lines = [
            "motion_cost: task_focus_cpu_pct=2.4 task_background_cpu_pct=0.6 "
            "task_focus_draws=2.1 task_background_draws=0.1",
            "binary_size: app_binary_mb=61.25 daemon_binary_mb=20.5 cli_binary_mb=9.75",
            "gate2: gate2_key_to_glyph_p95_ms=18.50 gate2_hidden_draws_per_s=0.10",
            'flow_bench: {"terminal_key_flood_to_glyph_p95_ms": 24.1, '
            '"app_rss_per_hidden_terminal_mb": 9.5}',
            "smoke: first_frame_ms=120.0 first_data_ms=200.0 keymap_ms=1.5 first_draw_ms=40.2 "
            "app_rss_smoke_mb=150.3",
        ]
        runs = perf.collect(["\n".join(lines)])
        self.assertTrue(set(runs) - {"first_frame_ms", "first_data_ms"} <= perf.REPORTED)
        self.assertEqual(runs["app_binary_mb"], [61.25])
        self.assertEqual(runs["gate2_key_to_glyph_p95_ms"], [18.5])
        rows = perf.check({"gated_ms": [1], "shown_ms": [1], **runs}, {})
        self.assertEqual(failed(rows), [])
        self.assertEqual(result(rows, "terminal_key_to_echo_p95_ms"), "no data")
        self.assertEqual(result(rows, "task_focus_draws"), "ok")

    def test_a_missing_gated_number_fails(self):
        rows = perf.check({"shown_ms": [1]}, {})
        self.assertEqual(failed(rows), ["gated_ms"])
        self.assertEqual(result(rows, "gated_ms"), "missing")


class Rules(unittest.TestCase):
    def setUp(self):
        self.targets = perf.TARGETS
        self.required = perf.REQUIRED
        perf.TARGETS = {}

    def tearDown(self):
        perf.TARGETS = self.targets
        perf.REQUIRED = self.required

    def test_a_missing_required_number_fails_and_a_reported_one_does_not(self):
        perf.REQUIRED = {"need_ms"}
        rows = perf.check({}, {})
        self.assertIn("need_ms", failed(rows))
        self.assertEqual(result(rows, "need_ms"), "missing")
        self.assertEqual(result(rows, "term_draws_per_wake"), "no data")
        rows = perf.check({"need_ms": [1]}, {})
        self.assertNotIn("need_ms", failed(rows))

    def test_required_is_the_targets_the_old_rows_and_the_new_rows(self):
        self.assertTrue(set(self.targets) <= self.required)
        self.assertTrue(perf.EXISTING <= self.required)
        self.assertTrue(perf.NEW <= self.required)
        self.assertFalse(perf.NOT_BUILT & self.required)
        self.assertTrue(perf.NOT_BUILT <= perf.REPORTED)
        self.assertFalse(perf.NOT_BUILT & perf.NEW)
        for name in ["close_all_300_ms", "gate2_300_panes_frame_p99_ms", "dmg_mb", "index_build_100k_ok",
                     "focus_gain_draw_ms", "menu_open_200_draw_ms", "reconnect_grid_6_draws",
                     "index_all_start_ms", "start_agent_5000_ms", "pr_watch_burst_processes",
                     "diff_stats_300_expiry_spawns", "create_100k_fetch_ms", "create_100k_checkout_ms"]:
            self.assertIn(name, self.required)

    def test_the_tolerance_is_the_larger_of_20_percent_and_half_a_millisecond(self):
        # 20% of 1 ms is 0.2 ms: a `_ms` row may move 0.5 ms.
        self.assertFalse(perf.worse_than(1.4, 1.0, False, "x_ms"))
        self.assertTrue(perf.worse_than(1.6, 1.0, False, "x_ms"))
        # Other units keep the 20%.
        self.assertTrue(perf.worse_than(1.3, 1.0, False, "x_us"))
        self.assertFalse(perf.worse_than(1.1, 1.0, False, "x_us"))
        # 20% of 100 ms is more than 0.5 ms.
        self.assertFalse(perf.worse_than(119, 100, False, "x_ms"))
        self.assertTrue(perf.worse_than(121, 100, False, "x_ms"))
        # Higher is better: the same room below the baseline.
        self.assertFalse(perf.worse_than(0.85, 1.0, True, "x_mb_s"))
        self.assertTrue(perf.worse_than(0.75, 1.0, True, "x_mb_s"))
        self.assertFalse(perf.worse_than(0.6, 1.0, True, "x_ms"))

    def test_an_ok_flag_is_a_number_and_other_flags_are_not(self):
        self.assertEqual(perf.parse_line('{"index_build_100k_ok": true, "flag": true}'), {"index_build_100k_ok": 1.0})
        self.assertIn("index_build_100k_ok", perf.HIGHER_IS_BETTER)
        rows = perf.check({"index_build_100k_ok": [0]}, {"index_build_100k_ok": 1})
        self.assertEqual(result(rows, "index_build_100k_ok"), "slower than baseline (warning)")


class Main(unittest.TestCase):
    def test_prints_a_table_writes_medians_and_returns_the_result(self):
        with tempfile.TemporaryDirectory() as folder:
            folder = pathlib.Path(folder)
            baseline = folder / "baseline.json"
            baseline.write_text(json.dumps({"hook_p95_ms": None}))
            output = folder / "out.txt"
            output.write_text('daemon_bench: {"hook_p95_ms": 2, "echo_flood_p95_ms": 3}\n')
            medians = folder / "medians.json"
            text = io.StringIO()
            with contextlib.redirect_stdout(text), contextlib.redirect_stderr(io.StringIO()):
                code = perf.main(["--baseline", str(baseline), "--medians", str(medians), str(output)])
            # echo_agents_p95_ms is gated and missing.
            self.assertEqual(code, 1)
            self.assertIn("| hook_p95_ms | 2 | 1 | 5 | - | ok |", text.getvalue())
            self.assertIn("| echo_agents_p95_ms | - | 0 | 5 | - | **FAIL** missing |", text.getvalue())
            self.assertEqual(json.loads(medians.read_text())["echo_flood_p95_ms"], 3)

    def run_main(self, baseline, line):
        with tempfile.TemporaryDirectory() as folder:
            folder = pathlib.Path(folder)
            (folder / "baseline.json").write_text(json.dumps(baseline))
            (folder / "out.txt").write_text(line + "\n")
            out, err = io.StringIO(), io.StringIO()
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
                code = perf.main(["--baseline", str(folder / "baseline.json"), str(folder / "out.txt")])
            return code, out.getvalue(), err.getvalue()

    def test_a_slower_row_is_a_warning_and_the_summary_line_counts_both(self):
        targets, required = perf.TARGETS, perf.REQUIRED
        perf.TARGETS, perf.REQUIRED = {"gated_ms": (100, True)}, {"need_ms"}
        try:
            # 50% worse than the baseline: exit 0.
            code, out, err = self.run_main({"x_ms": 10}, 'b: {"x_ms": 15, "gated_ms": 1, "need_ms": 1}')
            self.assertEqual(code, 0)
            self.assertEqual(out.splitlines()[0], "perf-check: 0 failed, 1 warnings")
            self.assertIn("| x_ms | 15 | 1 | - | 10 | slower than baseline (warning) |", out)
            self.assertEqual(err, "")
            # A gated row over its target, and a missing REQUIRED row: exit 1, only they are named.
            code, out, err = self.run_main({"x_ms": 10}, 'b: {"x_ms": 15, "gated_ms": 101}')
            self.assertEqual(code, 1)
            self.assertEqual(out.splitlines()[0], "perf-check: 2 failed, 1 warnings")
            self.assertEqual(err.strip(), "perf-check: failed: gated_ms, need_ms")
            code, _, err = self.run_main({}, 'b: {"gated_ms": 1}')
            self.assertEqual(code, 1)
            self.assertEqual(err.strip(), "perf-check: failed: need_ms")
        finally:
            perf.TARGETS, perf.REQUIRED = targets, required

    def test_the_baseline_file_names_only_known_numbers(self):
        baseline = json.loads(pathlib.Path(perf.ROOT / "scripts" / "perf-baseline.json").read_text())
        self.assertTrue(set(perf.TARGETS) <= set(baseline))
        self.assertNotIn(None, baseline.values())
        # refresh_ms is the runner's display rate: shown, not compared.
        rows = (set(perf.TARGETS) | perf.REPORTED | perf.REQUIRED) - perf.NOT_BUILT - {"refresh_ms"}
        self.assertEqual(rows - set(baseline), set())

    def test_gate_2_show_latency_is_not_built_and_never_required(self):
        names = {"gate2_show_latency_p95_ms", "gate2_300_show_latency_p95_ms"}
        self.assertTrue(names <= perf.NOT_BUILT)
        self.assertFalse(names & perf.REQUIRED)
        rows = perf.check({}, {})
        for name in names:
            self.assertEqual(result(rows, name), "no data")
            self.assertNotIn(name, failed(rows))

    def test_the_gate_is_on_the_draw_rows_not_the_whole_action_rows(self):
        for name in ["task_switch_unseen_draw_p95_ms", "diff_click_draw_p95_ms"]:
            self.assertTrue(perf.TARGETS[name][1], name)
        for name in perf.WHOLE_ACTION:
            self.assertNotIn(name, perf.TARGETS)
            self.assertIn(name, perf.REQUIRED)
        # A whole-action row far over its old baseline only shows.
        rows = perf.check({"diff_click_p95_ms": [900]}, {"diff_click_p95_ms": 48})
        self.assertNotIn("diff_click_p95_ms", failed(rows))
        rows = perf.check({"diff_click_draw_p95_ms": [150]}, {})
        self.assertIn("diff_click_draw_p95_ms", failed(rows))


if __name__ == "__main__":
    unittest.main()
