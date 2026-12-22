// Tests of term.js, the pure terminal rules of the phone page. They run in CI only:
// node --test crates/natamux-daemon/tests/mobile-page/
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { existsSync, readFileSync } from "node:fs";

const here = new URL(".", import.meta.url);
const term = createRequire(import.meta.url)("../../src/mobile/page/term.js");
const runs = createRequire(import.meta.url)("../../src/mobile/page/runs.js");
// A fixture is a screen answer (screen-<name>.json, styled lines) or plain text (one plain run a line).
export function fixtureLines(name) {
  const styled = new URL(`../fixtures/mobile/screen-${name}.json`, here);
  if (existsSync(styled)) return JSON.parse(readFileSync(styled, "utf8")).lines;
  const text = readFileSync(new URL(`../fixtures/mobile/screen-${name}.txt`, here), "utf8");
  return text.replace(/\s+$/, "").split("\n").map((t) => [{ t }]);
}
// The question rules read the plain text of the lines.
const screen = (name) => term.texts(runs.screenLines(fixtureLines(name)));
const chipLabels = (q) => term.chips(q).map((c) => (c.num ? `${c.num} · ${c.text}` : c.text));

test("parse: numbered menu after a blank line (Claude Code)", () => {
  const lines = screen("claude-menu"), q = term.parse(lines);
  assert.match(lines[q.qi], /Which retry limit should I use for the refresh call\?/);
  assert.deepEqual(chipLabels(q), ["1 · 3 tries (current)", "2 · 5 tries", "3 · Retry until the session ends"]);
  assert.deepEqual(term.chips(q).map((c) => c.send), ["1", "2", "3"]);
  assert.equal(q.yn, false);
  // The card holds the question, the blank line and all options, not the input box below.
  assert.match(lines[q.end], /3\. Retry until the session ends/);
});

test("parse: cursor menu inside a box (Claude Code ❯ 1.)", () => {
  const lines = screen("claude-cursor"), q = term.parse(lines);
  assert.match(lines[q.qi], /Do you want to proceed\?/);
  assert.deepEqual(chipLabels(q), [
    "1 · Yes",
    "2 · Yes, and don't ask again for cargo test commands in /srv/shop",
    "3 · No, and tell Claude what to do differently (esc)",
  ]);
  assert.match(lines[q.end], /3\. No, and tell Claude/);
});

test("parse: cursor menu of Codex (› 1.)", () => {
  const q = term.parse(screen("codex-menu"));
  assert.deepEqual(chipLabels(q), [
    "1 · Yes, proceed (y)",
    "2 · Yes, and don't ask again for this command (a)",
    "3 · No, and tell Codex what to do differently (esc)",
  ]);
});

test("parse: y/n prompt gives the chips y and n", () => {
  for (const name of ["yn", "yn-brackets"]) {
    const lines = screen(name), q = term.parse(lines);
    assert.equal(q.yn, true, name);
    assert.deepEqual(term.chips(q).map((c) => c.send), ["y", "n"], name);
    assert.equal(q.qi, lines.length - 1, name);
  }
});

test("parse: no question gives no card and no chips", () => {
  // The only question in this screen is older than the last 12 non-empty lines.
  const q = term.parse(screen("none"));
  assert.equal(q, null);
  assert.deepEqual(term.chips(q), []);
});

test("parse: a question without options or y/n has a card but no chips", () => {
  const q = term.parse(["Reading the file", "", "What name should the new module get?"]);
  assert.equal(q.qi, 2);
  assert.deepEqual(term.chips(q), []);
});

test("parse: at most 4 numbered options", () => {
  const lines = ["Pick one?", ..."123456".split("").map((n) => `  ${n}. option ${n}`)];
  assert.deepEqual(term.chips(term.parse(lines)).map((c) => c.send), ["1", "2", "3", "4"]);
});

test("parse: the last question wins, and box characters are ignored", () => {
  const lines = ["│ Old question?   │", "│ ❯ 1. old        │", "", "│ New question?   │", "│ ❯ 1. new        │", "│   2. newer      │"];
  const q = term.parse(lines);
  assert.equal(q.qi, 3);
  assert.deepEqual(chipLabels(q), ["1 · new", "2 · newer"]);
});

test("parse: a question 12 non-empty lines back is still found, 13 is not", () => {
  const filler = (n) => Array.from({ length: n }, (_, i) => `step ${i}`);
  assert.notEqual(term.parse(["Go on?", ...filler(11)]), null);
  assert.equal(term.parse(["Go on?", ...filler(12)]), null);
});

test("parse: a question wrapped over hard rows is one card, up to a blank row or a less indented row", () => {
  const cases = [
    [["", "  Do you want me to stop the job now so you can run the", "  next stage again?", ""], 1, 2,
      "Do you want me to stop the job now so you can run the next stage again?"],
    [["", "  Pick what to do next:", "  - keep the old name,", "  - use the new name,", "  - or drop the file?"], 1, 4,
      "Pick what to do next: - keep the old name, - use the new name, - or drop the file?"],
    [["  - item one is done", "    and tested.", "  - item two needs a call,", "    should I make it?"], 2, 3,
      "- item two needs a call, should I make it?"],
    [["  Should I keep the cache? Or should I", "  drop it and read again?"], 0, 1,
      "Should I keep the cache? Or should I drop it and read again?"],
    [["⏺ Should I also rename the", "  old test file?"], 0, 1, "⏺ Should I also rename the old test file?"],
    [["work", "", "Go on?"], 2, 2, "Go on?"],
  ];
  for (const [lines, qs, qi, ask] of cases) {
    const q = term.parse(lines);
    assert.deepEqual([q.qs, q.qi, q.ask], [qs, qi, ask], lines.join("|"));
  }
});

test("parse: a question has at most 6 rows, and stops at a numbered row", () => {
  const long = [...Array.from({ length: 7 }, (_, i) => `  row ${i}`), "  last row?"];
  const q = term.parse(long);
  assert.equal(q.qi - q.qs, 5);
  const menu = term.parse(["  1. first", "  2. second?"]);
  assert.equal(menu.qs, menu.qi);
});

test("parse: a box-only row stops the walk; boxed rows take their indent without the bars", () => {
  const edge = term.parse(["  old output", "╰──────╯", "  Go on?"]);
  assert.deepEqual([edge.qs, edge.qi], [2, 2]);
  // Without unbox the "│" rows would share the indent of "  intro" and take "  head" too.
  const boxed = term.parse(["  head", "  intro", "  │ Keep the old  │", "  │ name?         │"]);
  assert.deepEqual([boxed.qs, boxed.qi, boxed.ask], [1, 3, "intro Keep the old name?"]);
});

test("parse: yn comes from the last question row only", () => {
  assert.ok(term.parse(["  Overwrite the file", "  now? (y/n)"]).yn);
  const q = term.parse(["  Type (y/n) to answer, or", "  do you want help?"]);
  assert.deepEqual([q.qs, q.qi, q.yn], [0, 1, false]);
});

test("markCard: only the question rows get a mark; a second call clears the old marks", () => {
  const els = Array.from({ length: 6 }, () => {
    const set = new Set();
    return { set, classList: { add: (...c) => c.forEach((x) => set.add(x)), remove: (...c) => c.forEach((x) => set.delete(x)) } };
  });
  const marks = () => els.map((e) => [...e.set].sort().join(" "));
  term.markCard(els, { qs: 2, qi: 3, end: 4 });
  assert.deepEqual(marks(), ["", "", "ln-q", "ln-q", "ln-q", ""]);
  term.markCard(els, { qs: 3, qi: 3, end: 5 });
  assert.deepEqual(marks(), ["", "", "", "ln-q", "ln-q", "ln-q"]);
  term.markCard(els, null);
  assert.deepEqual(marks(), ["", "", "", "", "", ""]);
});

test("menuRow and askRow", () => {
  assert.ok(term.menuRow("│ ❯ 1. Yes │"));
  assert.ok(term.menuRow("Overwrite it? (y/n)"));
  assert.ok(!term.menuRow("❯ draft text"));
  assert.ok(term.askRow("❯ what about this?"));
  assert.ok(!term.askRow("? for shortcuts"));
});

test("merge: a cut screen that slid still appends when the caller says so", () => {
  const old = Array.from({ length: 74 }, (_, i) => `l${i}`);
  const next = [...old.slice(2), "n1", "n2"];
  assert.deepEqual(term.merge(old, next, true), { mode: "append", added: ["n1", "n2"] });
  assert.equal(term.merge(old, next).mode, "rebuild");
});

// T-0508: the window is the daemon's `max`; the caller says when it is full.
test("merge: a full window of 300 lines that slid appends; under 300 it is a redraw", () => {
  const full = Array.from({ length: 300 }, (_, i) => `l${i}`);
  const slid = [...full.slice(2), "n1", "n2"];
  assert.equal(slid.length, 300);
  assert.deepEqual(term.merge(full, slid, slid.length >= 300), { mode: "append", added: ["n1", "n2"] });
  // 80 lines is no full window any more: the old 80 default must not count it as slid.
  const eighty = full.slice(0, 80), cut = [...eighty.slice(2), "n1", "n2"];
  assert.equal(term.merge(eighty, cut, cut.length >= 300).mode, "rebuild");
  assert.equal(term.merge(eighty, cut).mode, "rebuild");
});

// T-0498: the agent's input area is drawn; the question rules read the lines without it.
test("asks: the texts without the last `tail` rows; no tail gives every row", () => {
  const term_ = ["Shall I go on?", "", "────────", "❯ ", "────────", "  accept edits on"].map((text) => ({ text }));
  assert.deepEqual(term.asks({ term: term_, tail: 5 }), ["Shall I go on?"]);
  assert.deepEqual(term.asks({ term: term_ }), term_.map((l) => l.text));
  assert.deepEqual(term.asks({ term: term_, tail: 0 }).length, 6);
  assert.deepEqual(term.asks({ term: [], tail: 5 }), []);
  assert.equal(term.questionLast(term.asks({ term: term_, tail: 5 }), { end: 0 }), true);
  assert.equal(term.questionLast(term.asks({ term: term_ }), { end: 0 }), false);
});

test("lastText: box borders count as empty", () => {
  assert.equal(term.lastText(["a", "b", "", "╰────╯"]), 1);
  assert.equal(term.lastText([]), -1);
});

test("merge: same, append, window slide and redraw", () => {
  assert.deepEqual(term.merge(["a", "b"], ["a", "b"]), { mode: "same", added: [] });
  assert.deepEqual(term.merge(["a", "b"], ["a", "b", "c"]), { mode: "append", added: ["c"] });
  assert.deepEqual(term.merge([], ["a"]).mode, "rebuild");
  assert.deepEqual(term.merge(["a", "b"], ["a", "x"]).mode, "rebuild");
  const full = Array.from({ length: 80 }, (_, i) => `l${i}`);
  const slid = [...full.slice(2), "n1", "n2"];
  assert.deepEqual(term.merge(full, slid, true), { mode: "append", added: ["n1", "n2"] });
});

test("merge: screen lines count by text and style", () => {
  const line = (t, style) => runs.line([{ t, ...style }]);
  const old = [line("a"), line("b")];
  assert.equal(term.merge(old, [line("a"), line("b")]).mode, "same");
  // The same text in a new colour is a change, and it is a redraw, not new lines.
  assert.equal(term.merge(old, [line("a"), line("b", { fg: 1 })]).mode, "rebuild");
  const more = term.merge(old, [line("a"), line("b"), line("c", { b: true })]);
  assert.equal(more.mode, "append");
  assert.deepEqual(more.added.map((l) => l.text), ["c"]);
});

test("arrivals: newest update first, one entry per id, the visible task left out", () => {
  const task = (id, at, state = "needs") => ({ id, at, state });
  // The API lists newest first: T-3 is the newest.
  const first = term.arrivals([], [task("T-3", "2026-12-15T10:03"), task("T-2", "2026-12-15T10:02")], null);
  assert.deepEqual(first.map((x) => x.id), ["T-3", "T-2"]);
  // A second batch while the banner shows: T-1 is newer than both, T-3 comes again with a later time.
  const next = term.arrivals(first, [task("T-1", "2026-12-15T10:05"), task("T-3", "2026-12-15T10:04")], null);
  assert.deepEqual(next.map((x) => x.id), ["T-1", "T-3", "T-2"]);
  assert.equal(next[1].at, "2026-12-15T10:04");
  assert.deepEqual(term.arrivals(next, [], { id: "T-1" }).map((x) => x.id), ["T-3", "T-2"]);
  assert.deepEqual(term.arrivals([], [task("T-4", "2026-12-15T10:06", "running")], null), []);
});

test("questionLast: true only when no text follows the card", () => {
  const lines = ["work", "Proceed?", "1. yes", "2. no"];
  const q = term.parse(lines);
  assert.equal(term.questionLast(lines, q), true);
  assert.equal(term.questionLast([...lines, "", "esc to cancel"], q), false);
  assert.equal(term.questionLast([], null), false);
});

test("applyTasks: the reply hold hides only the old wait, not a new wait or failure after Running", () => {
  const poll = (group, state, updatedAt = "2026-12-15T10:00:00Z") => ({ tasks: [{ id: "T-1", title: "t", group, state, updatedAt, since: "2026-12-15T10:00:00Z" }] });
  const real = Date.now;
  let now = 1_000_000;
  Date.now = () => now;
  try {
    for (const [group, state] of [["needs-you", "needs-input"], ["needs-you", "failed"]]) {
      const m = new Map();
      term.applyTasks(m, poll("needs-you", "needs-input"), true);
      const t = m.get("T-1");
      // A reply was sent: eight-second hold, shown as Working.
      Object.assign(t, { state: "working", label: "Working", hold: now + 8000, holdKey: t.key, fresh: true });
      // The old wait still shows: hidden, no arrival, label stays Working.
      now += 500;
      assert.deepEqual(term.applyTasks(m, poll("needs-you", "needs-input"), false), []);
      assert.equal(t.state, "working");
      assert.equal(t.label, "Working");
      // The daemon confirms Running: the hold ends.
      now += 500;
      assert.deepEqual(term.applyTasks(m, poll("working", "running"), false), []);
      assert.equal(t.state, "working");
      // A new wait or failure within the old eight seconds shows at once, with its own label and a stale screen.
      now += 4000;
      const wn = t.wn || 0;
      assert.deepEqual(term.applyTasks(m, poll(group, state), false).map((x) => x.id), ["T-1"]);
      assert.equal(t.state, "needs");
      assert.notEqual(t.label, "Working");
      assert.equal(t.wn, wn + 1);
      assert.equal(t.fresh, false);
    }
  } finally { Date.now = real; }
});

test("applyTasks: a failure or newer wait between polls ends the hold at once", () => {
  const poll = (state, updatedAt) => ({ tasks: [{ id: "T-1", title: "t", group: "needs-you", state, updatedAt, since: "2026-12-15T10:00:00Z" }] });
  for (const [state, upd] of [["failed", "2026-12-15T10:00:05Z"], ["needs-input", "2026-12-15T10:00:05Z"]]) {
    const m = new Map();
    term.applyTasks(m, poll("needs-input", "2026-12-15T10:00:00Z"), true);
    const t = m.get("T-1");
    Object.assign(t, { state: "working", label: "Working", hold: Date.now() + 8000, holdKey: t.key, fresh: true });
    const wn = t.wn || 0;
    assert.deepEqual(term.applyTasks(m, poll(state, upd), false).map((x) => x.id), ["T-1"]);
    assert.equal(t.state, "needs");
    assert.equal(t.label, state === "failed" ? "Failed" : "Needs input");
    assert.equal(t.wn, wn + 1);
    assert.equal(t.fresh, false);
  }
});

test("applyTasks: a failed task keeps why it failed, and drops it when it works again", () => {
  const poll = (state, group, more) => ({ tasks: [{ id: "T-1", title: "t", group, state, updatedAt: "2026-12-15T10:00:00Z", ...more }] });
  const m = new Map();
  term.applyTasks(m, poll("failed", "needs-you", { reason: "sign-in failed" }), true);
  assert.equal(m.get("T-1").reason, "sign-in failed");
  term.applyTasks(m, poll("failed", "needs-you", { reason: null }), false);
  assert.equal(m.get("T-1").reason, "");
  term.applyTasks(m, poll("failed", "needs-you", { reason: "sign-in failed" }), false);
  term.applyTasks(m, poll("running", "working"), false);
  assert.equal(m.get("T-1").reason, "");
});

test("applyTasks: a wait that changes with no hold drops the old screen and starts a new read", () => {
  const poll = (state, updatedAt) => ({ tasks: [{ id: "T-1", title: "t", group: "needs-you", state, updatedAt, since: "2026-12-15T10:00:00Z" }] });
  for (const state of ["needs-input", "failed"]) {
    const m = new Map();
    term.applyTasks(m, poll("needs-input", "2026-12-15T10:00:00Z"), true);
    const t = m.get("T-1");
    t.fresh = true;
    const wn = t.wn || 0;
    // Same wait again: nothing changes.
    assert.deepEqual(term.applyTasks(m, poll("needs-input", "2026-12-15T10:00:00Z"), false), []);
    assert.equal(t.wn || 0, wn);
    assert.equal(t.fresh, true);
    // A newer wait, or a failure, replaces it.
    term.applyTasks(m, poll(state, "2026-12-15T10:00:05Z"), false);
    assert.equal(t.wn, wn + 1);
    assert.equal(t.fresh, false);
  }
});

test("applyTasks: a task in review waits for approval, and the wait leaves with its detail", () => {
  const poll = (group, state, waits) => ({ tasks: [{ id: "T-1", title: "t", group, state, waits, updatedAt: "2026-12-19T10:00:00Z" }] });
  const m = new Map();
  assert.deepEqual(term.applyTasks(m, poll("working", "running", null), true), []);
  const t = m.get("T-1");
  assert.equal(t.waits, null);
  // A new approval wait is an arrival, like any wait.
  assert.deepEqual(term.applyTasks(m, poll("needs-you", "review", "approve"), false).map((x) => x.id), ["T-1"]);
  assert.equal(t.state, "needs");
  assert.equal(t.waits, "approve");
  assert.equal(term.waitWord(t), "Approve");
  t.approve = { stage: "spec" };
  assert.deepEqual(term.applyTasks(m, poll("needs-you", "review", "approve"), false), []);
  assert.deepEqual(t.approve, { stage: "spec" });
  // Approved on the Mac: no wait, and the old stage detail goes too.
  term.applyTasks(m, poll("working", "running", null), false);
  assert.equal(t.waits, null);
  assert.equal(t.approve, null);
  assert.equal(term.waitWord({ waits: null }), "Waiting");
});

test("applyRow: the row of a stage answer shows at once", () => {
  const t = { id: "T-1", state: "needs", waits: "approve", stage: "Spec", hold: 5 };
  const row = { id: "T-1", group: "working", state: "running", stage: "plan", waits: null, updatedAt: "2026-12-19T10:00:01Z" };
  term.applyRow(t, row);
  assert.deepEqual(
    { state: t.state, label: t.label, stage: t.stage, waits: t.waits, key: t.key, hold: t.hold },
    { state: "working", label: "Working", stage: "plan", waits: null, key: "running|2026-12-19T10:00:01Z", hold: 0 },
  );
});

// T-0498: the phone draws the shell's own grid; the font fits its columns to the width of the area
// (the phone width minus 2 x 20 px padding). 0.6: the cell width per px of a monospace font.
test("fontFor: 74 columns fit a phone at 7 to 13 px; 154 columns take 7 px and pan", () => {
  for (const width of [320, 372]) { // 360 px and 412 px phones
    const f = term.fontFor(width, 74, 0.6);
    assert.ok(f.font >= 7 && f.font <= 13, `${width}: ${f.font}`);
    assert.equal(f.pan, false, String(width));
    assert.ok(74 * 0.6 * f.font <= width, "the grid fits");
  }
  assert.deepEqual(term.fontFor(320, 74, 0.6), { font: 7.2, pan: false });
  assert.deepEqual(term.fontFor(372, 74, 0.6), { font: 8.37, pan: false });
  assert.deepEqual(term.fontFor(320, 154, 0.6), { font: 7, pan: true });
  assert.deepEqual(term.fontFor(50, 74, 0.6), { font: 7, pan: true });
  assert.deepEqual(term.fontFor(2000, 20, 0.6), { font: 13, pan: false });
  // A new column count gives a new font.
  assert.ok(term.fontFor(372, 100, 0.6).font < term.fontFor(372, 74, 0.6).font);
  for (const bad of [[0, 74, 0.6], [320, 0, 0.6], [320, 74, 0], [320, 74, NaN], [320, undefined, 0.6]]) {
    assert.equal(term.fontFor(...bad), null, String(bad));
  }
});

test("caption: the age of the screen; no size case", () => {
  const now = 100000;
  assert.equal(term.caption(true, now, now, 300), "The terminal is not open on the Mac");
  assert.equal(term.caption(false, 0, now, 300), "Loading the screen");
  assert.equal(term.caption(false, now - 1500, now, 300), "Last 300 lines, updated just now");
  assert.equal(term.caption(false, now - 7000, now, 300), "Last 300 lines, updated 7 s ago");
  assert.equal(term.caption(false, now - 7000, now, runs.FALLBACK_MAX), "Last 80 lines, updated 7 s ago");
  assert.equal(term.caption.length, 4);
});

test("parse: an option soft-wrapped onto 2 grid rows keeps its first row as the chip; the mark covers both", () => {
  const lines = ["work", "", "Pick a branch?", "", "  1. main", "  2. a long branch name that the terminal soft wr",
    "aps onto the next row", "", "esc to cancel"];
  const q = term.parse(lines);
  assert.deepEqual([q.qs, q.qi, q.end], [2, 2, 6]);
  assert.deepEqual(chipLabels(q), ["1 · main", "2 · a long branch name that the terminal soft wr"]);
  const els = lines.map(() => {
    const set = new Set();
    return { set, classList: { add: (...c) => c.forEach((x) => set.add(x)), remove: (...c) => c.forEach((x) => set.delete(x)) } };
  });
  term.markCard(els, q);
  assert.deepEqual(els.map((e) => [...e.set].sort().join(" ")),
    ["", "", "ln-q", "ln-q", "ln-q", "ln-q", "ln-q", "", ""]);
  // A blank row ends the option; a fifth option is not taken as the fourth one's second row.
  assert.equal(term.parse(["Go?", "", "  1. a", "", "  more"]).end, 2);
  assert.equal(term.parse(["Go?", "", "  1. a", "  2. b", "  3. c", "  4. d", "  5. e"]).end, 5);
});
test("fitFont: a browser's minimum font size or autosizing sets the cell, not the 7 px that was asked", () => {
  // min: the browser's minimum font size in px (0: none). draw: the advance of one letter the
  // browser draws at a size it was asked for. The gauge is 10 cells at 40 px, or at the grid font
  // while fitFont measures the drawn cell.
  const fit = (min, draw = (px) => 0.6 * px, cols = 154) => {
    const vars = {};
    const termEl = { style: { setProperty: (k, v) => (vars[k] = v) } };
    const lines = { offsetWidth: 320, clientWidth: 320, getBoundingClientRect: () => ({ width: 320 }) };
    const gauge = { style: { fontSize: "" } };
    gauge.getBoundingClientRect = () => ({ width: 10 * draw(Math.max(min, parseFloat(gauge.style.fontSize) || 40)) });
    globalThis.getComputedStyle = (e) => ({ fontSize: e === gauge ? "40px" : Math.max(min, parseFloat(vars["--term-font"])) + "px" });
    try {
      const cell = term.fitFont(termEl, lines, gauge, cols);
      assert.equal(gauge.style.fontSize, "", "the gauge is back at 40 px");
      return { cell, font: vars["--term-font"] };
    } finally {
      delete globalThis.getComputedStyle;
    }
  };
  const plain = fit(0), big = fit(12);
  assert.equal(plain.font, "7px");
  assert.ok(Math.abs(plain.cell - 4.2) < 1e-9);
  assert.equal(big.font, "12px");
  assert.ok(Math.abs(big.cell - 7.2) < 1e-9);
  // T-0502: autosizing draws 1.25 times the grid font while the computed size stays 7 px.
  const boosted = fit(0, (px) => 0.6 * (px === 40 ? px : px * 1.25));
  assert.ok(Math.abs(parseFloat(boosted.font) - 8.75) < 1e-9, boosted.font);
  assert.ok(Math.abs(boosted.cell - 5.25) < 1e-9);
  // Whole-px letters (Chrome on Linux) are no bigger font: the cell stays the fitted one. At 71
  // columns the font is 7.51 px and a letter of 4.506 px is drawn 5 px wide.
  for (const cols of [154, 71, 41]) {
    const fitted = fit(0, (px) => 0.6 * px, cols), rounded = fit(0, (px) => (px === 40 ? 24 : Math.round(0.6 * px)), cols);
    assert.deepEqual(rounded, fitted, String(cols));
  }
});

// T-0513: the list sorts newest created first, as the desktop's newest_first; an update never moves a row.
test("newest: created time desc, ties by id desc, update time ignored", () => {
  const m = new Map();
  const list = (upd) => ({ tasks: [
    { id: "T-1", group: "working", state: "running", createdAt: "2026-12-01T00:00:00Z", updatedAt: upd },
    { id: "T-3", group: "working", state: "running", createdAt: "2026-12-03T00:00:00Z", updatedAt: "2026-12-03T00:00:00Z" },
    { id: "T-2", group: "working", state: "running", createdAt: "2026-12-03T00:00:00Z", updatedAt: "2026-12-04T00:00:00Z" },
  ] });
  term.applyTasks(m, list("2026-12-01T00:00:00Z"), true);
  const order = () => [...m.values()].sort(term.newest).map((t) => t.id);
  assert.deepEqual(order(), ["T-3", "T-2", "T-1"]);
  term.applyTasks(m, list("2026-12-09T00:00:00Z"), false); // T-1 changed last: keeps its place
  assert.deepEqual(order(), ["T-3", "T-2", "T-1"]);
  // A missing or bad createdAt sorts last instead of breaking the sort.
  term.applyTasks(m, { tasks: [{ id: "T-9", group: "idle", state: "idle", updatedAt: "2026-12-09T00:00:00Z" }] }, false);
  assert.equal(m.get("T-9").made, 0);
});

// T-0513: the thumb of the terminal's vertical bar.
test("vThumb: size follows the part in view, min 24 px, ends touch the track ends", () => {
  assert.deepEqual(term.vThumb(400, 500, 1000, 0), { size: 200, at: 0 });
  assert.deepEqual(term.vThumb(400, 500, 1000, 500), { size: 200, at: 200 }); // at the end: bottom = track bottom
  assert.deepEqual(term.vThumb(400, 500, 1000, 250), { size: 200, at: 100 });
  assert.equal(term.vThumb(400, 100, 100000, 0).size, 24);
  assert.equal(term.vThumb(400, 100, 100000, 99900).at, 376);
  assert.equal(term.vThumb(400, 500, 1000, 900).at, 200); // iOS overscroll past the end stays in the track
  assert.equal(term.vThumb(400, 500, 1000, -40).at, 0);
});

test("overLimit: the trimmed length in code points; null when it fits", () => {
  assert.equal(term.overLimit(` ${"x".repeat(4000)}\n`, 4000), null);
  assert.equal(term.overLimit("x".repeat(4001), 4000), "4001 / 4000");
  assert.equal(term.overLimit("\u{1f600}".repeat(4000), 4000), null);
});
