// Tests of prompt.js: which end of a screen is the agent's own input area. They run in CI only:
// node --test crates/natamux-daemon/tests/mobile-page/
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { existsSync, readFileSync } from "node:fs";

const need = createRequire(import.meta.url);
const prompt = need("../../src/mobile/page/prompt.js");
const term = need("../../src/mobile/page/term.js");
const runs = need("../../src/mobile/page/runs.js");

const fix = (file) => new URL(`../fixtures/mobile/${file}`, import.meta.url);
const answer = (name) => JSON.parse(readFileSync(fix(`screen-${name}.json`), "utf8"));
// A fixture as screen lines: the styled answer, or a text file with one plain run a line.
const fixtureLines = (name) => existsSync(fix(`screen-${name}.json`)) ? answer(name).lines
  : readFileSync(fix(`screen-${name}.txt`), "utf8").replace(/\s+$/, "").split("\n").map((t) => [{ t }]);
const linesOf = (name) => runs.screenLines(answer(name).lines);
const texts = (lines) => lines.map((l) => l.text);
const lastText = (lines) => lines.at(-1).text.trim();
// Plain rows, one run each; a row given as an array of runs is used as it is.
const rows = (list) => list.map((x) => runs.line(Array.isArray(x) ? x : [{ t: x }]));
const RULE = "─".repeat(40);
const band = (t, bg = "#202020") => [{ t: t.padEnd(40), bg }];
// out / rule / n-1 draft rows / anchor / rule / status rows; the cursor is on the anchor.
function box({ above = 1, under = 2, anchor = "❯ " } = {}) {
  const list = ["done.", "", RULE, ...Array(above - 1).fill("  draft row"), anchor, RULE, ...Array(under).fill("  status")];
  return { lines: rows(list), cursor: { line: 2 + above, shown: true } };
}
const hidden = ({ lines, cursor }) => prompt.cut(lines, cursor) !== lines;

test("Claude Code idle: the rule box and the rows under it go; history rules and bands stay", () => {
  const lines = linesOf("prompt-claude"), { cursor } = answer("prompt-claude");
  const b = prompt.block(lines, cursor);
  assert.equal(b.top, 10);
  assert.equal(b.anchor, 11);
  const cut = prompt.cut(lines, cursor);
  assert.equal(lastText(cut), "✻ Worked for 42s");
  assert.ok(prompt.ruleRow(cut[0].text));
  assert.equal(cut[1].runs[0].bg, 8);
  const q = term.parse(texts(cut));
  assert.deepEqual([q.qs, q.qi], [5, 6]);
});

test("Claude Code working: the box, status rows and the agents list go", () => {
  const lines = linesOf("prompt-claude-working"), { cursor } = answer("prompt-claude-working");
  assert.match(lastText(prompt.cut(lines, cursor)), /^✻ Cogitating/);
});

test("cursor-agent idle: the band with a drawn caret goes, user bands in history stay", () => {
  const lines = linesOf("prompt-cursor"), { cursor } = answer("prompt-cursor");
  const b = prompt.block(lines, cursor);
  assert.deepEqual([b.top, b.anchor], [9, 10]);
  const cut = prompt.cut(lines, cursor);
  assert.match(lastText(cut), /The fix is in the second read\.$/);
  assert.equal(cut[0].runs[1].bg, 235);
  assert.ok(!texts(cut).some((t) => t.includes("dd a follow")));
});

test("cursor-agent working: the caret wins over a hidden cursor with no shape", () => {
  const lines = linesOf("prompt-cursor-working");
  for (const cursor of [{ line: null, shown: false }, { line: 2, shown: false }]) {
    assert.match(lastText(prompt.cut(lines, cursor)), /Thinking/, JSON.stringify(cursor));
  }
});

test("a menu in the box keeps all of it", () => {
  const lines = runs.screenLines(fixtureLines("claude-cursor"));
  const line = texts(lines).findIndex((t) => t.includes("❯ 1. Yes"));
  assert.equal(prompt.block(lines, { line, shown: true }), null);
  assert.equal(prompt.cut(lines, { line, shown: true }), lines);
});

test("the old Claude box: the input box goes, the menu above keeps its chips", () => {
  const lines = runs.screenLines(fixtureLines("claude-menu"));
  const line = texts(lines).findLastIndex((t) => t.startsWith("│ >"));
  assert.equal(line, lines.length - 3);
  const cut = prompt.cut(lines, { line, shown: true });
  assert.match(lastText(cut), /3\. Retry until the session ends/);
  const q = term.parse(texts(cut));
  assert.equal(q.options.length, 3);
  assert.ok(term.questionLast(texts(cut), q));
  assert.equal(prompt.cut(lines, undefined), lines);
});

test("a plain shell prompt has no shape", () => {
  const lines = rows(["$ ls", "src  tests", "$ "]);
  assert.equal(prompt.cut(lines, { line: 2, shown: true }), lines);
});

test("a band needs the cursor in it", () => {
  const lines = rows(["done.", "", band(" "), band("› type here"), band(" "), "", "  status"]);
  assert.equal(prompt.cut(lines, { line: null, shown: true }), lines);
  assert.deepEqual(texts(prompt.cut(lines, { line: 3, shown: true })), ["done."]);
});

test("a drawn caret counts only while the cursor is hidden, and only as one cell near the end", () => {
  const base = answer("prompt-cursor");
  const lines = runs.screenLines(base.lines);
  assert.equal(prompt.cut(lines, { line: null, shown: true }), lines);
  const wide = structuredClone(base.lines);
  const at = wide[10].findIndex((r) => r.x);
  wide[10][at].t = "Ad";
  wide[10][at + 1].t = "d a follow-up";
  const two = runs.screenLines(wide);
  assert.equal(prompt.cut(two, base.cursor), two);
  // The caret is on line 10: the 12th line from the end is still read, the 13th is not.
  const tail = (n) => runs.screenLines([...base.lines, ...Array(n).fill([{ t: "  more status" }])]);
  const near = tail(6), far = tail(7);
  assert.equal(near.length - 12, 10);
  assert.notEqual(prompt.cut(near, base.cursor), near);
  assert.equal(prompt.cut(far, base.cursor), far);
});

test("an inverse run of wide cells is a highlight, not a caret", () => {
  const base = answer("prompt-cursor");
  const lines = structuredClone(base.lines);
  const at = lines[10].findIndex((r) => r.x);
  lines[10].splice(at, 0, { ...lines[10][at], t: "界", w: 2 });
  const two = runs.screenLines(lines);
  assert.equal(prompt.cut(two, base.cursor), two);
});

test("limits: rule 8 lines above, band of 12 rows, 12 lines under the box", () => {
  assert.ok(hidden(box({ above: 8 })));
  assert.ok(!hidden(box({ above: 9 })));
  const bands = (n) => ({ lines: rows(["done.", "", ...Array(n).fill(band(" ")), "  status"]), cursor: { line: 7, shown: true } });
  assert.ok(hidden(bands(12)));
  assert.ok(!hidden(bands(13)));
  assert.ok(hidden(box({ under: 12 })));
  assert.ok(!hidden(box({ under: 13 })));
});

test("guards: a question row other than the anchor, or a menu row, keeps all", () => {
  assert.ok(hidden(box({ anchor: "❯ what about this?" })));
  const draft = rows(["done.", "", RULE, "❯ first part?", "  second part", RULE, "  status"]);
  assert.equal(prompt.cut(draft, { line: 4, shown: true }), draft);
  assert.ok(!hidden(box({ anchor: "❯ 1. do this" })));
});

test("a bad cursor field cuts nothing", () => {
  const lines = linesOf("prompt-claude");
  for (const cursor of [undefined, null, {}, { line: "3" }, { line: -1 }, { line: 999 }, { line: 1.5 }]) {
    assert.equal(prompt.cut(lines, cursor), lines, JSON.stringify(cursor));
  }
  // Only shown === false hides the cursor; other values count as shown, so no drawn caret is read.
  const drawn = linesOf("prompt-cursor");
  for (const shown of ["false", 0]) assert.equal(prompt.cut(drawn, { line: null, shown }), drawn, String(shown));
});

test("a band row needs 20 cells of one background; x and d flags do not change the sum", () => {
  const at = (row) => rows(["done.", "", row, "  status"]);
  const cutAt = (row) => { const lines = at(row); return prompt.cut(lines, { line: 2, shown: true }) !== lines; };
  assert.ok(!cutAt([{ t: " ".repeat(19), bg: 236 }]));
  assert.ok(cutAt([{ t: " ".repeat(20), bg: 236 }]));
  assert.ok(cutAt([{ t: " ".repeat(10), bg: 236, x: true }, { t: " ".repeat(10), bg: 236, d: true }]));
});

test("a rule above only, with no rule or band under it, has no shape", () => {
  const lines = rows(["done.", "", RULE, "> ", "  status"]);
  assert.equal(prompt.cut(lines, { line: 3, shown: true }), lines);
});

test("rule rows", () => {
  for (const t of ["╭──────────╮", "▄▄▄▄▄▄▄▄▄▄", "── input ────────────────"]) assert.ok(prompt.ruleRow(t), t);
  for (const t of ["│ > │", "└ ▸test-spec ──────────────┘", "-----------"]) assert.ok(!prompt.ruleRow(t), t);
});

test("no program names in the rule", () => {
  const src = readFileSync(new URL("../../src/mobile/page/prompt.js", import.meta.url), "utf8");
  assert.doesNotMatch(src, /claude|codex|gemini|copilot|aider|follow-up/i);
});

// T-0496: on Windows the Mac cannot tell what runs (`program: null`), so the page cuts there too
// (pick.js `cuts`, the gate app.js uses). The cut stays safe: a plain shell prompt has no closed shape.
const pick = need("../../src/mobile/page/pick.js");
const shown = (x, lines, cursor, alt) => (pick.cuts(x, alt) ? prompt.cut(lines, cursor) : lines);
test("through the gate: program null cuts an agent's input area, a plain PowerShell prompt keeps every row", () => {
  const [win] = pick.clean([{ name: "1", stage: null, agent: null, group: "idle", program: null }]);
  const lines = linesOf("prompt-claude"), { cursor } = answer("prompt-claude");
  assert.ok(shown(win, lines, cursor).length < lines.length);
  const shell = rows(["PS C:\\work> git status", "On branch main", "nothing to commit", "", "PS C:\\work> "]);
  assert.equal(shown(win, shell, { line: 4, shown: true }), shell);
  assert.equal(shown(win, shell, { line: null, shown: false }), shell);
  // A program name and no agent (macOS shell, `vim`): the Claude screen shows in full, as before.
  const [mac] = pick.clean([{ name: "1", stage: null, agent: null, group: "idle", program: "zsh" }]);
  assert.equal(shown(mac, lines, cursor), lines);
});

// T-0498: a full-screen program (alt false when Windows does not report the alternate screen) may
// draw its input box at the top: a cut must never leave an empty terminal.
test("a cut that leaves no row with text keeps all lines", () => {
  const top = rows([RULE, "❯ ", RULE, "  ctrl+p commands"]);
  assert.equal(prompt.cut(top, { line: 1, shown: true }), top);
  const framed = rows(["╭" + "─".repeat(38) + "╮", "│" + " ".repeat(38) + "│", RULE, "❯ ", RULE, "  status"]);
  assert.equal(prompt.cut(framed, { line: 3, shown: true }), framed);
  // Rows of other frame or block characters (U+2500-U+259F) are not text either.
  for (const row of ["┌" + "─".repeat(38) + "┐", "┃", "━".repeat(40), "▀▄".repeat(20), "█ ═══ ░▒▓"]) {
    const only = rows([row, "", RULE, "❯ ", RULE, "  status"]);
    assert.equal(prompt.cut(only, { line: 3, shown: true }), only, row);
  }
  const all = rows(["┌──┐", "┃", "━━━", "▀▄", RULE, "❯ ", RULE, "  status"]);
  assert.equal(prompt.cut(all, { line: 5, shown: true }), all);
  // One letter next to a frame is text: the cut stays.
  assert.deepEqual(texts(prompt.cut(rows(["┃ done", RULE, "❯ ", RULE, "  status"]), { line: 2, shown: true })), ["┃ done"]);
  // With text above the area the cut is as before.
  assert.deepEqual(texts(prompt.cut(box().lines, box().cursor)), ["done."]);
});

test("through the gate: no cut on the alternate screen, for an agent and for program null", () => {
  const [agent] = pick.clean([{ name: "1", stage: "implement", agent: "claude", group: "idle" }]);
  const [win] = pick.clean([{ name: "2", stage: null, agent: null, group: "idle", program: null }]);
  const lines = linesOf("prompt-claude"), { cursor } = answer("prompt-claude");
  for (const x of [agent, win]) {
    assert.ok(shown(x, lines, cursor, false).length < lines.length);
    assert.equal(shown(x, lines, cursor, true), lines);
  }
});
