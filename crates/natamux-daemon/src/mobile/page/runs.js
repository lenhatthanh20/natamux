"use strict";
// The lines of a screen answer: each line is a list of runs, a run is text with a style and the grid
// columns it covers. `plan` says how a line is drawn and has no DOM, so Node tests can load this
// file; `lineEl` builds the element.
(() => {
const named = (c) => Number.isInteger(c) && c >= 0 && c < 16;

// A line: its runs, its plain text (the question rules read it) and a key of text and style (merge).
function line(runs) {
  const rs = (Array.isArray(runs) ? runs : []).filter((r) => r && typeof r.t === "string");
  return { runs: rs, text: rs.map((r) => r.t).join(""), key: JSON.stringify(rs) };
}
// A row with a background shows even with no text: the empty rows of a coloured block.
const empty = (l) => l.text.trim() === "" && !l.runs.some((r) => r.bg != null || r.x === true);
// The most lines a task view keeps before the first screen answer, or from a daemon whose answer
// has no `max` (before T-0508).
const FALLBACK_MAX = 80;
// The last `max` lines of a screen answer, without empty lines at the end. On the alternate screen
// (alt) every row is kept, so the footer of a full-screen program stays last.
function screenLines(lines, alt, max = FALLBACK_MAX) {
  const all = (Array.isArray(lines) ? lines : []).map(line);
  while (!alt && all.length && empty(all[all.length - 1])) all.pop();
  return all.slice(-max);
}

// The CSS colour of a colour value: a theme colour for 0-15, the xterm cube and gray ramp for
// 16-255 (as terminals/term/colors.rs of the app), "#rrggbb" as sent. null: the default colour.
function css(c) {
  if (typeof c === "string") return /^#[0-9a-f]{6}$/i.test(c) ? c : null;
  if (!Number.isInteger(c) || c < 0 || c > 255) return null;
  return c < 16 ? `var(--a${c})` : `rgb(${cube(c).join(",")})`;
}
// The red, green and blue (0-255) of a colour 16-255.
function cube(c) {
  const step = (v) => (v ? v * 40 + 55 : 0), i = c - 16, gray = (c - 232) * 10 + 8;
  return c < 232 ? [step(Math.floor(i / 36)), step(Math.floor(i / 6) % 6), step(i % 6)] : [gray, gray, gray];
}

// ---- the desktop's minimum contrast rule, a port of natamux-app terminals/term/contrast.rs ----
// Text whose APCA lightness contrast with its background is below 45 gets a new lightness, then
// less saturation, and black or white as the last resort.
const HEX = /^#[0-9a-f]{6}$/i;
const toHex = (rgb) => "#" + rgb.map((v) => Math.round(Math.min(1, Math.max(0, v)) * 255).toString(16).padStart(2, "0")).join("");
const fromHex = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16) / 255);
const lum = ([r, g, b]) => 0.2126729 * r ** 2.4 + 0.7151522 * g ** 2.4 + 0.072175 * b ** 2.4;
const soft = (y) => (y > 0.022 ? y : y + (0.022 - y) ** 1.414);
// The APCA contrast Lc: positive for dark text on light, negative for light text on dark.
function lc(text, back) {
  const t = soft(lum(text)), b = soft(lum(back));
  if (Math.abs(b - t) < 0.0005) return 0;
  if (b > t) { const raw = (b ** 0.56 - t ** 0.57) * 1.14; return raw < 0.1 ? 0 : (raw - 0.027) * 100; }
  const raw = (b ** 0.65 - t ** 0.62) * 1.14;
  return raw > -0.1 ? 0 : (raw + 0.027) * 100;
}
function toHsl([r, g, b]) {
  const max = Math.max(r, g, b), min = Math.min(r, g, b), d = max - min, l = (max + min) / 2;
  if (!d) return [0, 0, l];
  const h = max === r ? (g - b) / d + (g < b ? 6 : 0) : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
  return [h / 6, l > 0.5 ? d / (2 - max - min) : d / (max + min), l];
}
function toRgb([h, s, l]) {
  const c = (1 - Math.abs(2 * l - 1)) * s, x = c * (1 - Math.abs(((h * 6) % 2) - 1)), m = l - c / 2;
  return [[c, x, 0], [x, c, 0], [0, c, x], [0, x, c], [x, 0, c], [c, 0, x]][Math.floor(h * 6) % 6].map((v) => v + m);
}
// The text colour to draw on a background, both "#rrggbb". The same string back: nothing to fix.
function contrast(fgHex, bgHex, min = 45) {
  const back = fromHex(bgHex), [h, s, l] = toHsl(fromHex(fgHex));
  const ok = (hsl) => Math.abs(lc(toRgb(hsl), back)) >= min;
  if (ok([h, s, l])) return fgHex;
  const darker = lum(back) > 0.5; // a light background: search toward black
  for (const f of [1, 0.8, 0.6, 0.4, 0.2, 0]) {
    let low = darker ? 0 : l, high = darker ? l : 1, best = l;
    for (let n = 0; n < 20; n++) {
      const mid = (low + high) / 2, c = Math.abs(lc(toRgb([h, s * f, mid]), back)), pass = c >= min;
      if (pass) best = mid;
      if (pass === darker) low = mid; else high = mid;
      if (Math.abs(c - min) < 1) { best = mid; break; }
    }
    if (ok([h, s * f, best])) return toHex(toRgb([h, s * f, best]));
  }
  if (ok([h, 0, l])) return toHex(toRgb([h, 0, l]));
  return Math.abs(lc([1, 1, 1], back)) > Math.abs(lc([0, 0, 0], back)) ? "#ffffff" : "#000000";
}
// A colour value as "#rrggbb": `pal` gives the theme's value of a CSS variable, `other` names the
// variable of the default colour. null: not known, so nothing is fixed.
function hex(c, pal, other) {
  const h = typeof c === "string" ? c : named(c) ? pal("a" + c)
    : Number.isInteger(c) && c > 15 && c < 256 ? toHex(cube(c).map((v) => v / 255)) : pal(other);
  return HEX.test(h) ? h : null;
}
// A named colour as text on the default background: the colour the desktop draws after its
// minimum contrast rule (--t0 to --t15 of term.css; a colour the rule leaves alone has no --t).
const text = (c) => `var(--t${c},var(--a${c}))`;
// How a run looks: classes, and the colours no class gives (set through the CSSOM, which the
// page's style-src 'self' allows). Inverse swaps the colours; dim is 70 % of the text colour, as
// the desktop terminal draws it. With `pal` (the theme's colours), text on a background of the run's
// own gets the desktop's contrast rule; a 256 or true colour text is the program's choice and stays.
function look(r, pal) {
  const cls = [], swap = !!r.x, fg = swap ? r.bg : r.fg, bg = swap ? r.fg : r.bg;
  let color = null, back = null;
  if (named(bg) && !swap) cls.push("b" + bg); else back = css(bg) || (swap ? "var(--term-fg)" : null);
  const fixed = named(fg) && !swap && css(bg) === null; // named text on the default background
  if (fixed && !r.d) cls.push("f" + fg); else color = (fixed ? text(fg) : css(fg)) || (swap ? "var(--term-bg)" : null);
  if (pal && (swap || css(bg) !== null) && !(typeof fg === "string" || fg > 15)) {
    const f = hex(fg, pal, swap ? "term-bg" : "term-fg"), b = hex(bg, pal, swap ? "term-fg" : "term-bg");
    const seen = f && b ? contrast(f, b) : f;
    if (seen !== f) color = seen;
  }
  if (r.d) color = `color-mix(in srgb,${color || "var(--term-fg)"} 70%,transparent)`;
  if (r.b) cls.push("sb");
  if (r.i) cls.push("si");
  if (r.u) cls.push("su");
  if (r.s) cls.push("ss");
  return { cls: cls.join(" "), color, back };
}
// The grid columns of a run: `w` from the daemon (wide characters, marks), else its code points.
const cols = (r) => (Number.isInteger(r.w) && r.w >= 0 ? r.w : [...r.t].length);
// How a line is drawn: one part per run, with its columns. Box characters stay text: each run has
// the fixed width of its columns, so a column is at the same place in every row and nothing wraps.
const plan = (l, pal) => l.runs.map((r) => ({ t: r.t, w: cols(r), ...look(r, pal) }));

// The colours of the theme on screen, read from the page's CSS variables. data-theme (theme.js)
// names the theme; app.js redraws the terminal when it changes.
let pal = null, palTheme = null;
function palette() {
  const theme = document.documentElement.dataset.theme;
  if (!pal || theme !== palTheme) {
    const cs = getComputedStyle(document.documentElement), seen = {};
    pal = (n) => (seen[n] ??= cs.getPropertyValue("--" + n).trim());
    palTheme = theme;
  }
  return pal;
}
// DOM: text only ever goes through textContent. cell: the width of one grid column in px.
function lineEl(l, cell) {
  const d = document.createElement("div");
  d.className = "ln";
  for (const p of plan(l, palette())) {
    const s = document.createElement("span");
    s.className = p.cls ? "run " + p.cls : "run";
    if (p.color) s.style.color = p.color;
    if (p.back) s.style.backgroundColor = p.back;
    s._c = p.w;
    s.style.width = p.w * cell + "px";
    s.textContent = p.t;
    d.append(s);
  }
  return d;
}
// A new font: every run of the drawn lines keeps its columns.
function widen(root, cell) {
  for (const s of root.querySelectorAll(".run")) s.style.width = s._c * cell + "px";
}

// The index in `next` of row i of `old`, or -1. A redraw may drop or add rows above it, and rows
// repeat (blank ones), so up to 5 rows from it on count; of two equal finds the nearer one wins.
function sameRow(old, next, i) {
  let best = -1, most = 0;
  for (let j = 0; j < next.length; j++) {
    let n = 0;
    while (n < 5 && i + n < old.length && j + n < next.length && old[i + n].text === next[j + n].text) n++;
    if (n > most || (n && n === most && Math.abs(j - i) < Math.abs(best - i))) { most = n; best = j; }
  }
  return best;
}
// Call before the rows `old` in `root` are replaced by `next`, and the result after it: the first
// row in view of `term` is then where it was.
function keepRow(term, root, old, next) {
  const edge = (e) => e.getBoundingClientRect(), top = edge(term).top;
  const i = [...root.children].findIndex((e) => edge(e).bottom > top);
  const j = i < 0 ? -1 : sameRow(old, next, i), was = j < 0 ? 0 : edge(root.children[i]).top;
  return () => {
    if (j >= 0) term.scrollBy({ top: edge(root.children[j]).top - was, behavior: "instant" });
  };
}

const api = { FALLBACK_MAX, line, screenLines, css, contrast, look, plan, lineEl, widen, sameRow, keepRow };
if (typeof module !== "undefined") module.exports = api;
else window.NxRuns = api;
})();
