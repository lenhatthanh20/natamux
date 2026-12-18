"use strict";
// The lines of a screen answer: each line is a list of runs, a run is text with a style. `plan` says
// how a line is drawn and has no DOM, so Node tests can load this file; `lineEl` builds the element.
(() => {
const BOX = "\\u2500-\\u257f";
const BOX_ONLY = new RegExp(`^[${BOX} ]+$`), BOX_RUN = new RegExp(`([${BOX}]{4,})`);
// A row of only these is the empty row of a frame, not a rule.
const BARS = "│┃║", BARS_ONLY = /^[│┃║ ]*$/;
const named = (c) => Number.isInteger(c) && c >= 0 && c < 16;

// A line: its runs, its plain text (the question rules read it) and a key of text and style (merge).
function line(runs) {
  const rs = (Array.isArray(runs) ? runs : []).filter((r) => r && typeof r.t === "string");
  return { runs: rs, text: rs.map((r) => r.t).join(""), key: JSON.stringify(rs) };
}
// The last 80 lines of a screen answer, without empty lines at the end.
function screenLines(lines) {
  const all = (Array.isArray(lines) ? lines : []).map(line);
  while (all.length && all[all.length - 1].text.trim() === "") all.pop();
  return all.slice(-80);
}

// The CSS colour of a colour value: a theme colour for 0-15, the xterm cube and gray ramp for
// 16-255 (as terminals/term/colors.rs of the app), "#rrggbb" as sent. null: the default colour.
function css(c) {
  if (typeof c === "string") return /^#[0-9a-f]{6}$/i.test(c) ? c : null;
  if (!Number.isInteger(c) || c < 0 || c > 255) return null;
  if (c < 16) return `var(--a${c})`;
  const step = (v) => (v ? v * 40 + 55 : 0), i = c - 16, gray = (c - 232) * 10 + 8;
  return c < 232 ? `rgb(${step(Math.floor(i / 36))},${step(Math.floor(i / 6) % 6)},${step(i % 6)})`
    : `rgb(${gray},${gray},${gray})`;
}
// A named colour as text on the default background: the colour the desktop draws after its
// minimum contrast rule (--t0 to --t15 of term.css; a colour the rule leaves alone has no --t).
const text = (c) => `var(--t${c},var(--a${c}))`;
// How a run looks: classes, and the colours no class gives (set through the CSSOM, which the
// page's style-src 'self' allows). Inverse swaps the colours; dim is 70 % of the text colour, as
// the desktop terminal draws it.
function look(r) {
  const cls = [], swap = !!r.x, fg = swap ? r.bg : r.fg, bg = swap ? r.fg : r.bg;
  let color = null, back = null;
  if (named(bg) && !swap) cls.push("b" + bg); else back = css(bg) || (swap ? "var(--term-fg)" : null);
  const fixed = named(fg) && !swap && css(bg) === null; // named text on the default background
  if (fixed && !r.d) cls.push("f" + fg); else color = (fixed ? text(fg) : css(fg)) || (swap ? "var(--term-bg)" : null);
  if (r.d) color = `color-mix(in srgb,${color || "var(--term-fg)"} 70%,transparent)`;
  if (r.b) cls.push("sb");
  if (r.i) cls.push("si");
  if (r.u) cls.push("su");
  if (r.s) cls.push("ss");
  return { cls: cls.join(" "), color, back };
}
// The text colour of a run as a CSS value, for a rule drawn in its place. null: the default.
const ink = (r) => { const k = look({ ...r, d: false }); return k.color || (named(r.fg) && !r.x ? css(r.fg) : null); };

// A bar at the start or the end of a line is not drawn: the line gets a left border in its colour.
function cutBars(runs) {
  const rs = runs.map((r) => ({ ...r }));
  let bar = null;
  const first = rs.find((r) => r.t.trim() !== "");
  if (first && BARS.includes(first.t.trimStart()[0])) {
    const at = first.t.search(/\S/);
    bar = first;
    first.t = first.t.slice(0, at) + first.t.slice(at + 1);
  }
  const last = rs.findLast((r) => r.t.trim() !== "");
  if (last && BARS.includes(last.t.trimEnd().slice(-1))) {
    bar = bar || last;
    last.t = last.t.trimEnd().slice(0, -1).trimEnd();
    rs.length = rs.indexOf(last) + 1; // only blanks came after the bar
  }
  return { rs, bar };
}
// How a line is drawn. Box characters never reach the screen as rows of text, so they cannot wrap:
//  - only box characters: one thin rule ({ rule: true });
//  - 4 or more in a row inside other text: a rule that fills the rest of the line (a part with rule: true);
//  - a bar at the start or end: a left border (box: true).
// bx is the colour of the rule or border (null: the default colour).
function plan(l) {
  const boxRun = l.runs.find((r) => new RegExp(`[${BOX}]`).test(r.t));
  if (boxRun && BOX_ONLY.test(l.text) && !BARS_ONLY.test(l.text)) return { rule: true, bx: ink(boxRun), parts: [] };
  const { rs, bar } = boxRun ? cutBars(l.runs) : { rs: l.runs, bar: null };
  const parts = [];
  for (const r of rs) {
    const k = look(r);
    r.t.split(BOX_RUN).forEach((t, i) => {
      if (i % 2) parts.push({ rule: true, bx: ink(r) }); else if (t) parts.push({ t, ...k });
    });
  }
  return { rule: false, box: !!bar, bx: bar ? ink(bar) : null, flex: parts.some((p) => p.rule), parts };
}

// DOM: text only ever goes through textContent.
function lineEl(l) {
  const p = plan(l), d = document.createElement("div");
  d.className = "ln" + (p.rule ? " ln-rule" : "") + (p.box ? " ln-box" : "") + (p.flex ? " ln-flex" : "");
  if (p.bx) d.style.setProperty("--bx", p.bx);
  for (const part of p.parts) {
    if (!part.rule && !part.cls && !part.color && !part.back && !p.flex) { d.append(part.t); continue; }
    const s = document.createElement("span");
    if (part.rule) { s.className = "rule-in"; if (part.bx) s.style.setProperty("--bx", part.bx); }
    else {
      if (part.cls) s.className = part.cls;
      if (part.color) s.style.color = part.color;
      if (part.back) s.style.backgroundColor = part.back;
      s.textContent = part.t;
    }
    d.append(s);
  }
  return d;
}

const api = { line, screenLines, css, look, plan, lineEl };
if (typeof module !== "undefined") module.exports = api;
else window.NxRuns = api;
})();
