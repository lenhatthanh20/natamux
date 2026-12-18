// Tests of the styled screen lines of the phone page (runs.js). Run: node --test crates/natamux-daemon/tests/mobile-page/
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import fs from "node:fs";

const runs = createRequire(import.meta.url)("../../src/mobile/page/runs.js");
const plan = (...rs) => runs.plan(runs.line(rs));
const texts = (p) => p.parts.map((x) => (x.rule ? "<rule>" : x.t));

test("line: plain text and a key of text and style; bad runs are dropped", () => {
  const l = runs.line([{ t: "ab", fg: 1 }, null, { t: 5 }, { t: "c" }]);
  assert.equal(l.text, "abc");
  assert.equal(l.runs.length, 2);
  assert.notEqual(l.key, runs.line([{ t: "ab" }, { t: "c" }]).key);
  assert.equal(runs.line("no list").text, "");
});

test("screenLines: the last 80 lines, no empty lines at the end; a bad answer has none", () => {
  const many = Array.from({ length: 200 }, (_, i) => [{ t: `line ${i}` }]);
  const lines = runs.screenLines([...many, [], [{ t: "  " }]]);
  assert.equal(lines.length, 80);
  assert.equal(lines[79].text, "line 199");
  assert.deepEqual(runs.screenLines([[], []]), []);
  assert.deepEqual(runs.screenLines(undefined), []);
});

test("css: theme colours, the 256 colour cube, the gray ramp and hex", () => {
  assert.equal(runs.css(1), "var(--a1)");
  assert.equal(runs.css(15), "var(--a15)");
  assert.equal(runs.css(16), "rgb(0,0,0)");
  assert.equal(runs.css(208), "rgb(255,135,0)");
  assert.equal(runs.css(231), "rgb(255,255,255)");
  assert.equal(runs.css(232), "rgb(8,8,8)");
  assert.equal(runs.css(255), "rgb(238,238,238)");
  assert.equal(runs.css("#7fa8ff"), "#7fa8ff");
  // Anything else is the default colour: a value from the answer never becomes CSS as it is.
  for (const bad of [256, -1, 1.5, "red", "#fff", "#7fa8ff;background:url(x)", null, undefined, {}]) {
    assert.equal(runs.css(bad), null);
  }
});

test("look: classes for named colours and styles, CSSOM colours for the rest", () => {
  assert.deepEqual(runs.look({ t: "x" }), { cls: "", color: null, back: null });
  assert.deepEqual(runs.look({ t: "x", fg: 2, b: true, i: true, u: true, s: true }),
    { cls: "f2 sb si su ss", color: null, back: null });
  // On a background of its own the text keeps the theme colour, as sent.
  assert.deepEqual(runs.look({ t: "x", fg: 2, bg: 4 }), { cls: "b4", color: "var(--a2)", back: null });
  assert.deepEqual(runs.look({ t: "x", fg: 2, bg: "#102030" }), { cls: "", color: "var(--a2)", back: "#102030" });
  assert.deepEqual(runs.look({ t: "x", fg: 208, bg: "#102030" }), { cls: "", color: "rgb(255,135,0)", back: "#102030" });
});

test("look: inverse swaps the colours, dim is 70 % of the text colour", () => {
  assert.deepEqual(runs.look({ t: "x", x: true }), { cls: "", color: "var(--term-bg)", back: "var(--term-fg)" });
  assert.deepEqual(runs.look({ t: "x", x: true, fg: 1, bg: 208 }), { cls: "", color: "rgb(255,135,0)", back: "var(--a1)" });
  assert.equal(runs.look({ t: "x", d: true }).color, "color-mix(in srgb,var(--term-fg) 70%,transparent)");
  assert.deepEqual(runs.look({ t: "x", d: true, fg: 3 }),
    { cls: "", color: "color-mix(in srgb,var(--t3,var(--a3)) 70%,transparent)", back: null });
});

test("plan: a row of box characters is one rule in its colour", () => {
  assert.deepEqual(plan({ t: "╭──────────╮", fg: 8 }), { rule: true, bx: "var(--a8)", parts: [] });
  assert.deepEqual(plan({ t: "  ────────  " }), { rule: true, bx: null, parts: [] });
  assert.equal(plan({ t: "├────┼────┤", fg: "#405060" }).bx, "#405060");
  // The empty row of a frame is a row with a border, not a second rule.
  const empty = plan({ t: "│        │", fg: 8 });
  assert.equal(empty.rule, false);
  assert.equal(empty.box, true);
});

test("plan: 4 or more box characters inside text become a rule that fills the line", () => {
  const p = plan({ t: "── Plan ", b: true }, { t: "──────────────", fg: 8 });
  assert.equal(p.flex, true);
  assert.deepEqual(texts(p), ["── Plan ", "<rule>"]);
  assert.equal(p.parts[1].bx, "var(--a8)");
  assert.deepEqual(texts(plan({ t: "ab ───── cd ──── ef" })), ["ab ", "<rule>", " cd ", "<rule>", " ef"]);
  assert.equal(plan({ t: "a ─── b" }).flex, false); // 3 fit on a line as text
});

test("plan: a bar at the start or the end becomes a left border", () => {
  const p = plan({ t: "│", fg: 8 }, { t: " > Fix login timeout      " }, { t: "│", fg: 8 });
  assert.equal(p.box, true);
  assert.equal(p.bx, "var(--a8)");
  assert.equal(p.parts.map((x) => x.t).join("").trimEnd(), " > Fix login timeout");
  const one = plan({ t: "│ quoted text" });
  assert.equal(one.box, true);
  assert.equal(one.parts.map((x) => x.t).join(""), " quoted text");
  // A bar inside the text stays text.
  const mid = plan({ t: "a │ b" });
  assert.equal(mid.box, false);
  assert.deepEqual(texts(mid), ["a │ b"]);
});

test("plan: plain and styled text keeps its runs", () => {
  const p = plan({ t: "error", fg: 9, b: true }, { t: ": mismatched types" });
  assert.deepEqual(p, { rule: false, box: false, bx: null, flex: false, parts: [
    { t: "error", cls: "f9 sb", color: null, back: null }, { t: ": mismatched types", cls: "", color: null, back: null }] });
});

// The desktop raises the contrast of named text colours (natamux-app terminals/term/contrast.rs);
// its golden table has, per theme, each colour and the colour drawn on the terminal background.
test("named text colours on the default background are the ones the desktop draws", () => {
  const read = (p) => fs.readFileSync(new URL(p, import.meta.url), "utf8");
  const css = read("../../src/mobile/page/term.css"), app = read("../../src/mobile/page/app.css");
  const golden = JSON.parse(read("../../../natamux-app/tests/golden/terminal/macos/contrast.json"));
  const vars = (block) => Object.fromEntries([...block.matchAll(/--([a-z-]+\d*):(#[0-9a-f]{6})/g)].map((m) => [m[1], m[2]]));
  const [light, dark] = css.split("@media (prefers-color-scheme:dark)").map(vars);
  const [appLight, appDark] = app.split("@media (prefers-color-scheme:dark)").map(vars);
  for (const [theme, own, bg] of [["Natamux Light", light, appLight["term-bg"]],
    ["Natamux Dark", { ...light, ...dark }, appDark["term-bg"]]]) {
    const rows = golden.filter((r) => r[0] === theme);
    assert.equal(rows.length, 16);
    rows.forEach(([, , colour, back, drawn], i) => {
      assert.equal(back.slice(0, 7), bg, `${theme}: --term-bg`);
      assert.equal(own["a" + i], colour.slice(0, 7), `${theme}: --a${i}`); // backgrounds keep the theme colour
      assert.equal(own["t" + i] || own["a" + i], drawn.slice(0, 7), `${theme}: text colour ${i}`);
      assert.notEqual(own["t" + i] || own["a" + i], bg, `${theme}: text colour ${i} shows on the background`);
    });
  }
  // The dark black is the background colour itself: as text it must not use it.
  assert.equal(dark.a0, appDark["term-bg"]);
  assert.equal(dark.t0, "#999ea8");
  for (let i = 0; i < 16; i++) assert.ok(css.includes(`.f${i}{color:var(--t${i},var(--a${i}))}`), `.f${i}`);
  assert.equal(runs.look({ t: "x", fg: 0 }).cls, "f0");
});

// Text on a background of the run's own: the page computes the desktop's rule itself (manual test F1, F2).
const read = (p) => fs.readFileSync(new URL(p, import.meta.url), "utf8");
const channels = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
const apart = (a, b) => Math.max(...channels(a).map((v, i) => Math.abs(v - channels(b)[i])));
// The light theme's CSS variables, as the page reads them from the document.
const lightPal = () => {
  const css = read("../../src/mobile/page/term.css") + read("../../src/mobile/page/app.css");
  return (n) => (css.match(new RegExp(`--${n}:(#[0-9a-f]{6})`)) || [])[1] || "";
};
const light = (hex) => channels(hex).every((v) => v > 140);

test("contrast: the same colours as the desktop's golden table", () => {
  const golden = JSON.parse(read("../../../natamux-app/tests/golden/terminal/macos/contrast.json"))
    .filter(([, , fg]) => fg.endsWith("ff")); // the rule keeps alpha; the page has only opaque colours
  let off = 0;
  for (const [theme, name, fg, back, drawn] of golden) {
    const far = apart(runs.contrast(fg.slice(0, 7), back.slice(0, 7)), drawn) > 1;
    if (theme !== "random") assert.ok(!far, `${theme} ${name}`);
    else if (far) off++;
  }
  // The desktop computes in 32 bit floats: a few random pairs at the edge of the minimum land on
  // the other side here (9 of about 18,000 when written). They still pass the minimum.
  assert.ok(off <= 20, `${off} random pairs differ from the desktop`);
  assert.equal(runs.contrast("#2a2c33", "#fafafa"), "#2a2c33"); // enough contrast: the same string back
});

test("look: in the light theme, text on a dark background of the run is light", () => {
  const pal = lightPal();
  // F1: the agent's prompt block, gray on black.
  const prompt = runs.look({ t: "x", fg: 15, bg: 8 }, pal);
  assert.equal(prompt.cls, "b8");
  assert.equal(prompt.color, "#959595");
  assert.ok(light(runs.look({ t: "x", fg: 7, bg: 8 }, pal).color));
  // F2: the default text on a 256 colour and on a true colour background.
  assert.deepEqual(runs.look({ t: "x", bg: 57 }, pal), { cls: "", color: "#b9bbc3", back: "rgb(95,0,255)" });
  assert.ok(light(runs.look({ t: "x", bg: "#660066" }, pal).color));
  assert.ok(runs.look({ t: "x", bg: 57, d: true }, pal).color.startsWith("color-mix(in srgb,#b9bbc3 70%"));
  // Inverse: the swapped colours are the pair.
  assert.ok(light(runs.look({ t: "x", fg: 4, bg: 1, x: true }, pal).color));
});

test("look: text that needs no fix, and text in a colour of the program, stays", () => {
  const pal = lightPal();
  assert.deepEqual(runs.look({ t: "x", bg: "#ffffff" }, pal), runs.look({ t: "x", bg: "#ffffff" }));
  assert.deepEqual(runs.look({ t: "x", x: true }, pal), runs.look({ t: "x", x: true }));
  assert.deepEqual(runs.look({ t: "x", fg: 2 }, pal), runs.look({ t: "x", fg: 2 })); // no own background: the --t tokens
  assert.equal(runs.look({ t: "x", fg: 17, bg: 16 }, pal).color, "rgb(0,0,95)");
  assert.equal(runs.look({ t: "x", fg: "#101010", bg: "#000000" }, pal).color, "#101010");
  // A theme colour the page cannot read: nothing is fixed.
  assert.deepEqual(runs.look({ t: "x", fg: 15, bg: 8 }, () => ""), runs.look({ t: "x", fg: 15, bg: 8 }));
});
