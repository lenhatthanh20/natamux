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
  assert.deepEqual(term.merge(full, slid), { mode: "append", added: ["n1", "n2"] });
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
