#!/usr/bin/env python3
"""Tests of crate-sizes.py. Run: python3 -I scripts/crate-sizes.test.py"""

import importlib.util
import pathlib
import unittest

spec = importlib.util.spec_from_file_location(
    "crate_sizes", pathlib.Path(__file__).with_name("crate-sizes.py")
)
cs = importlib.util.module_from_spec(spec)
spec.loader.exec_module(cs)

MB = 1048576
NM = [
    f"0000000000001000 {MB:016x} T natamux_app::main",
    f"0000000000002000 {MB // 2:016x} t <alloc::vec::Vec<T> as core::ops::Drop>::drop",
    f"0000000000003000 {MB // 2:016x} t <&mut natamux_app::x::Y as core::fmt::Debug>::fmt",
    f"0000000000004000 {MB:016x} r ts_parse_table",
    f"0000000000005000 {MB // 4:016x} t tree_sitter_php::language",
    f"0000000000006000 {MB // 4:016x} T ts_parser_new",
    "0000000000007000 U printf",
    "                 U strlen",
    "0000000000008000 zz t not_hex",
]


class Sizes(unittest.TestCase):
    def test_sums_by_the_first_path_word(self):
        crates, _ = cs.sizes(NM)
        self.assertEqual(crates["natamux_app"], MB + MB // 2)
        self.assertEqual(crates["alloc"], MB // 2)
        self.assertEqual(crates["ts_parse_table"], MB)

    def test_finds_the_grammar_symbols_and_not_the_runtime(self):
        _, grammar = cs.sizes(NM)
        self.assertEqual(grammar, MB + MB // 4)

    def test_the_line_has_the_largest_crates_and_the_grammar_row(self):
        crates, grammar = cs.sizes(NM)
        text = cs.line("app", crates, grammar, 2, True)
        self.assertEqual(
            text,
            "crate_size: app_crate_natamux_app_mb=1.50 app_crate_ts_parse_table_mb=1.00 "
            "syntax_grammars_mb=1.25",
        )


if __name__ == "__main__":
    unittest.main()
