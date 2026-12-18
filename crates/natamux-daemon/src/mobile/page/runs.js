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
function plan(l, pal) {
  const boxRun = l.runs.find((r) => new RegExp(`[${BOX}]`).test(r.t));
  if (boxRun && BOX_ONLY.test(l.text) && !BARS_ONLY.test(l.text)) return { rule: true, bx: ink(boxRun), parts: [] };
  const { rs, bar } = boxRun ? cutBars(l.runs) : { rs: l.runs, bar: null };
  const parts = [];
  for (const r of rs) {
    const k = look(r, pal);
    r.t.split(BOX_RUN).forEach((t, i) => {
      if (i % 2) parts.push({ rule: true, bx: ink(r) }); else if (t) parts.push({ t, ...k });
    });
  }
  return { rule: false, box: !!bar, bx: bar ? ink(bar) : null, flex: parts.some((p) => p.rule), parts };
}

// The colours of the theme on screen, read from the page's CSS variables.
// shortcut: a line drawn before the phone changes between light and dark keeps its fixed colours
// until the screen is drawn again; redraw on the media query change if that shows.
let pal = null, palDark = null;
function palette() {
  const dark = matchMedia("(prefers-color-scheme:dark)").matches;
  if (!pal || dark !== palDark) {
    const cs = getComputedStyle(document.documentElement), seen = {};
    pal = (n) => (seen[n] ??= cs.getPropertyValue("--" + n).trim());
    palDark = dark;
  }
  return pal;
}
// DOM: text only ever goes through textContent.
function lineEl(l) {
  const p = plan(l, palette()), d = document.createElement("div");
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

const api = { line, screenLines, css, contrast, look, plan, lineEl };
if (typeof module !== "undefined") module.exports = api;
else window.NxRuns = api;
})();
