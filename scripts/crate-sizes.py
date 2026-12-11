#!/usr/bin/env python3
"""Sums the symbol sizes of a binary by crate, from `nm -S -C` output on stdin (docs/perf.md).

Usage: nm -S -C BINARY | crate-sizes.py NAME [--top N] [--grammars]

NAME      row prefix: `<NAME>_crate_<crate>_mb` for the N (default 15) largest crates.
--grammars  also prints `syntax_grammars_mb`: the size of the tree-sitter grammar symbols.

An estimate: a generic that is built in the app counts for the crate of its first path word, and the
C parse tables of a grammar have no crate, so they are found by their `ts_` names. The binary must
not be stripped.
"""

import re
import sys

WORD = re.compile(r"^[<&*]*(?:(?:mut|const|dyn) )*([A-Za-z_][A-Za-z0-9_]*)")
# The tables and the lexer of a generated tree-sitter parser; the runtime has other `ts_` names.
GRAMMAR_C = re.compile(
    r"^ts_(small_|)parse_(table|actions)|^ts_(lex|symbol_|alias_|field_|primary_|non_terminal_|"
    r"supertype_|reserved_|unique_|external_|character_set|public_symbol)"
)


def crate_of(name):
    found = WORD.match(name)
    return found.group(1) if found else "other"


def is_grammar(name, crate):
    return (crate.startswith("tree_sitter_") and crate != "tree_sitter") or bool(GRAMMAR_C.match(name))


def sizes(lines):
    """({crate: bytes}, grammar bytes) of the lines `address size type name`."""
    crates = {}
    grammar = 0
    for line in lines:
        parts = line.rstrip("\n").split(None, 3)
        if len(parts) < 4:
            continue
        try:
            size = int(parts[1], 16)
        except ValueError:
            continue
        name = parts[3]
        crate = crate_of(name)
        crates[crate] = crates.get(crate, 0) + size
        if is_grammar(name, crate):
            grammar += size
    return crates, grammar


def line(prefix, crates, grammar, top, with_grammars):
    mb = lambda value: f"{value / 1048576:.2f}"
    largest = sorted(crates.items(), key=lambda item: (-item[1], item[0]))[:top]
    items = [f"{prefix}_crate_{crate}_mb={mb(size)}" for crate, size in largest]
    if with_grammars:
        items.append(f"syntax_grammars_mb={mb(grammar)}")
    return "crate_size: " + " ".join(items)


def main(argv):
    args = list(argv)
    with_grammars = "--grammars" in args
    if with_grammars:
        args.remove("--grammars")
    top = 15
    if "--top" in args:
        at = args.index("--top")
        top = int(args[at + 1])
        del args[at : at + 2]
    if len(args) != 1:
        print(__doc__, file=sys.stderr)
        return 2
    crates, grammar = sizes(sys.stdin)
    if not crates:
        print("crate-sizes: no symbol sizes on stdin (is the binary stripped?)", file=sys.stderr)
        return 1
    print(line(args[0], crates, grammar, top, with_grammars))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
