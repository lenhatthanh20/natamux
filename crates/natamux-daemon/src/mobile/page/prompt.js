"use strict";
// The input area a program draws at the end of its screen (its input box and the status rows under
// it). The page draws that area as the desktop does (T-0498); only the question rules and the chips
// leave it out (app.js `tail`). One rule for every program: an anchor (the cursor, or a drawn caret
// when the cursor is hidden) inside a closed shape (rules above and below, or a background band).
// When not sure, nothing is cut. No DOM: Node tests load this file.
(() => {
const T = typeof module !== "undefined" ? require("./term.js") : window.NxTerm;
const RULE_RUN = /[─━═╌╍┄┅┈┉▀▄]{8,}/;
const NEAR = 8, BAND_MAX = 12, TAIL = 12, LOOK = 12;

const cells = (t) => [...t].length;
// Box drawing and block elements.
const isBox = (c) => c >= "\u2500" && c <= "\u259f";
// A row with a character that is neither blank nor a frame or block character.
const hasText = (line) => [...line.text].some((c) => c.trim() !== "" && !isBox(c));
// A drawn line: 8 or more rule characters in a row, and box characters are 70 % of the ink.
function ruleRow(text) {
  if (!RULE_RUN.test(text)) return false;
  const ink = [...text].filter((c) => c.trim() !== "");
  return ink.filter(isBox).length >= 0.7 * ink.length;
}
// The background that covers the line (20 cells or more, and half of it or more), or null.
function bandOf(line) {
  const sum = new Map();
  for (const r of line.runs) if (r.bg != null) sum.set(String(r.bg), (sum.get(String(r.bg)) || 0) + cells(r.t));
  let c = null, n = 0;
  for (const [k, v] of sum) if (v > n) { c = k; n = v; }
  return n >= 20 && 2 * n >= cells(line.text) ? c : null;
}
// A program that draws its own caret hides the real cursor; its caret is one inverse cell. A wide
// cell is a run of its own, so an inverse run next to it is one highlight, not a caret.
const caret = (line) => line.runs.some((r, i, all) =>
  r.x === true && cells(r.t) === 1 && all[i - 1]?.x !== true && all[i + 1]?.x !== true);

// The anchors to try, in order: the cursor line, then (cursor hidden only) drawn carets near the end.
function anchors(lines, cursor) {
  const c = cursor && typeof cursor === "object" ? cursor : {};
  const out = Number.isInteger(c.line) && c.line >= 0 && c.line < lines.length ? [c.line] : [];
  if (c.shown === false) {
    for (let i = lines.length - 1; i >= Math.max(0, lines.length - LOOK); i--) if (caret(lines[i])) out.push(i);
  }
  return out;
}
// The closed shape around line a: a rule box, else a band of one colour. null: none.
function shape(lines, a) {
  if (!ruleRow(lines[a].text)) {
    let top = -1, bottom = -1;
    for (let i = a - 1; i >= Math.max(0, a - NEAR); i--) if (ruleRow(lines[i].text)) { top = i; break; }
    for (let i = a + 1; i <= Math.min(lines.length - 1, a + NEAR); i++) if (ruleRow(lines[i].text)) { bottom = i; break; }
    if (top >= 0 && bottom >= 0) return { top, bottom };
  }
  const c = bandOf(lines[a]);
  if (c === null) return null;
  let top = a, bottom = a;
  while (top > 0 && bandOf(lines[top - 1]) === c) top--;
  while (bottom < lines.length - 1 && bandOf(lines[bottom + 1]) === c) bottom++;
  if (a - top > NEAR || bottom - top + 1 > BAND_MAX) return null;
  if (top > 0 && ruleRow(lines[top - 1].text)) top--; // a drawn top edge
  return { top, bottom };
}

// The input area: { top, bottom, anchor }, or null. The first anchor with a shape decides; a menu,
// a y/n prompt or a question row (other than the anchor, which may hold a draft) keeps all of it.
function block(lines, cursor) {
  for (const a of anchors(lines, cursor)) {
    const s = shape(lines, a);
    if (!s) continue;
    if (lines.length - 1 - s.bottom > TAIL) return null;
    for (let i = s.top; i < lines.length; i++) {
      if (T.menuRow(lines[i].text) || (i !== a && T.askRow(lines[i].text))) return null;
    }
    return { top: s.top, bottom: s.bottom, anchor: a };
  }
  return null;
}
// The lines the question rules read: all up to the input area, without blank lines at the end. No area, or no row
// with text left (a full-screen program may draw its input box first, under frame or block rows
// only): the same array.
function cut(lines, cursor) {
  const b = block(lines, cursor);
  if (!b) return lines;
  let end = b.top;
  while (end > 0 && lines[end - 1].text.trim() === "") end--;
  const kept = lines.slice(0, end);
  return kept.some(hasText) ? kept : lines;
}

const api = { block, cut, ruleRow };
if (typeof module !== "undefined") module.exports = api;
else window.NxPrompt = api;
})();
