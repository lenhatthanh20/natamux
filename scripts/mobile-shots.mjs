// CI only (.github/workflows/mobile-page.yml): serves the phone page with fixture answers and checks it
// in Chromium. Usage: node scripts/mobile-shots.mjs <out dir>
// playwright is installed in a temp dir by the workflow (PLAYWRIGHT_DIR), never in the repo.
import http from "node:http";
import { createHash } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import { CHANGE_FILES, changesChecks, changesRoute } from "./mobile-shots-changes.mjs";
import { NEW_FILES, newTaskChecks, newTaskRoute, withMade } from "./mobile-shots-newtask.mjs";
import { PUSH_FILES, pushChecks, pushRoute } from "./mobile-shots-push.mjs";
import { QUESTION_FILES, questionChecks, questionRoute } from "./mobile-shots-questions.mjs";
import { STOP_FILES, stopChecks, stopRoute } from "./mobile-shots-stop.mjs";
import { themeChecks } from "./mobile-shots-theme.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const PAGE = path.join(root, "crates/natamux-daemon/src/mobile/page");
const FIX = path.join(root, "crates/natamux-daemon/tests/fixtures/mobile");
const OUT = path.resolve(process.argv[2] || "mobile-shots");
const { chromium } = createRequire(path.join(process.env.PLAYWRIGHT_DIR || root, "x.js"))("playwright");

/* ---------- fixture server: the page files, and fixture answers for the mobile routes ---------- */
const CSP = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self'; font-src 'self'; "
  + "worker-src 'self'; manifest-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";
const FILES = {
  "/": ["index.html", "text/html; charset=utf-8"], "/app.css": ["app.css", "text/css; charset=utf-8"],
  "/app.js": ["app.js", "text/javascript; charset=utf-8"], "/term.js": ["term.js", "text/javascript; charset=utf-8"],
  "/motion.js": ["motion.js", "text/javascript; charset=utf-8"], "/runs.js": ["runs.js", "text/javascript; charset=utf-8"],
  "/pick.js": ["pick.js", "text/javascript; charset=utf-8"], "/session.js": ["session.js", "text/javascript; charset=utf-8"],
  "/reply.js": ["reply.js", "text/javascript; charset=utf-8"], "/term.css": ["term.css", "text/css; charset=utf-8"],
  "/approve.js": ["approve.js", "text/javascript; charset=utf-8"],
  "/prompt.js": ["prompt.js", "text/javascript; charset=utf-8"],
  "/banner.js": ["banner.js", "text/javascript; charset=utf-8"],
  "/ended.js": ["ended.js", "text/javascript; charset=utf-8"],
  "/pr.js": ["pr.js", "text/javascript; charset=utf-8"],
  "/theme.js": ["theme.js", "text/javascript; charset=utf-8"],
  "/manifest.webmanifest": ["manifest.webmanifest", "application/manifest+json"],
  "/icon.png": ["icon.png", "image/png"],
  ...Object.fromEntries(["Regular", "Bold", "Italic", "BoldItalic"].map((face) => [`/lilex-${face.toLowerCase()}.ttf`,
    [`../../../../natamux-app/assets/fonts/lilex/Lilex-${face}.ttf`, "font/ttf"]])),
  ...NEW_FILES, ...QUESTION_FILES, ...CHANGE_FILES, ...STOP_FILES, ...PUSH_FILES,
};
const SCREENS = { "T-0412": "claude-menu", "T-0431": "claude-cursor", "T-0388": "yn" };
const XSS = "<img src=x onerror=alert(1)>";
const CODE = "K7M4XQ9PWD";
// A state of the fixture server: list, offline (the Mac does not answer), empty, xss.
let mode = "list";
const replies = [];
// Test hooks: a logout that never answers, and a change of the task list.
let logoutFails = false, patchList = null, replyFail = null, replyDelay = 0, screenTail = "";
// More hooks: a slow list answer, a revoked screen route, and a list request the Mac never answers.
let logoutGate = null, listUnauth = false, screenFails = 0, screenText = null, screenGate = null;
let replyGate = null, fileGate = null, fileText = null, fileCut = false, listGate = null, screen401 = false, hangList = false, listHits = 0, detailFails = 0;
let detailGate = null, extraFile = null; // hold one detail answer made now; add a file to later answers
// T-0489: a task that waits for approval. stageFail answers 409 or 500; stageGate holds the answer.
const APPROVE = { stage: "implement", name: "Implement", to: "implement",
  backTo: [{ id: "context", name: "Context" }, { id: "implement", name: "Implement" }] };
const stageCalls = [];
let stageFail = null, stageGate = null, approved = false, approveDetail = APPROVE;
// The agent's summary the task answer gets (T-0505); null: the fixture as it is.
const SUMMARY = "Added the export button and its tests. Found that big files time out. Left the docs page.";
let detailSummary = null;
// The state and the question id the task answer gets; null: the fixture as it is.
let detailState = null, detailQuestion = null;
// The pull request the task answer gets; null: the fixture as it is.
const PR = { number: 851, url: "https://github.com/o/r/pull/851", state: "open", checks: "failing" };
let detailPr = null;
const fixture = (name) => fs.readFileSync(path.join(FIX, name), "utf8");
// Terminals: the list of a task (terms(id), else one agent in terminal 1), a screen per terminal
// (text, lines, or { lines, cursor, cols, rows, alt }), and every screen read with its query.
// sizedReads: reads that named a size (T-0498: the phone never sends one); never cleared.
let terms = null, termScreens = {};
const screenReads = [], sizedReads = [];
// The grid of a fixture: the columns of the Mac pane it came from. Claude Code draws its box full width.
const COLS = { "claude-menu": 64 };
// The daemon sends one entry per grid row, so a fixture line wider than the grid becomes more rows.
// shortcut: cuts by code points, so a line with `w` runs (wide characters) must fit its grid.
const gridRows = (lines, cols) => lines.flatMap((l) => {
  if (l.some((r) => r.w !== undefined) || l.reduce((n, r) => n + [...r.t].length, 0) <= cols) return [l];
  const rows = [[]];
  let used = 0;
  for (const r of l) {
    const cps = [...r.t];
    for (let i = 0; i < cps.length;) {
      if (used === cols) { rows.push([]); used = 0; }
      const take = Math.min(cols - used, cps.length - i);
      rows.at(-1).push({ ...r, t: cps.slice(i, i + take).join("") });
      i += take; used += take;
    }
  }
  return rows;
});
const tm = (name, stage, group = "idle", agent = "claude") => ({ name, stage, agent: stage ? agent : null, state: "running", group });
// A screen is styled lines: screen-<name>.json when it exists, else the text file, one plain run a line.
const plain = (text) => text.replace(/\s+$/, "").split("\n").map((t) => (t ? [{ t }] : []));
function fixtureLines(name) {
  const styled = path.join(FIX, `screen-${name}.json`);
  return fs.existsSync(styled) ? JSON.parse(fs.readFileSync(styled, "utf8")).lines : plain(fixture(`screen-${name}.txt`));
}
// The answer of a screen read; null when that terminal is not open. The same rev gets no lines.
function screenAnswer(id, url) {
  const asked = url.searchParams.get("terminal"), terminal = asked || "1", rev = url.searchParams.get("rev");
  screenReads.push({ id, terminal: asked, rev, at: Date.now() });
  if (/[?&](cols|rows|fit)=/.test(url.search)) sizedReads.push(url.search);
  const open = terms && terms(id);
  if (open && !open.some((x) => x.name === terminal)) return null;
  const own = termScreens[terminal], grid = own && own.lines ? own : {}, cursor = grid.cursor;
  const name = own ? null : SCREENS[id] || "none", cols = grid.cols || COLS[name] || 74;
  const lines = gridRows(screenText !== null ? plain(screenText) : own ? (typeof own === "string" ? plain(own) : own.lines || own)
    : [...fixtureLines(name), ...(screenTail ? plain(screenTail) : [])], cols);
  const now = createHash("sha1").update(terminal + JSON.stringify(lines)).digest("hex").slice(0, 12);
  const size = { cols, rows: grid.rows || 32, alt: grid.alt === true };
  return rev === now ? { terminal, rev: now, same: true, size }
    : { terminal, rev: now, lines, size, ...(cursor !== undefined && { cursor }) };
}
// "-120s" in since, createdAt and updatedAt means 120 s ago, so wait ages stay the same on every run.
let clock = Date.now(); // one clock per scenario, so an unchanged task keeps its updatedAt between polls
const fresh = (v) => {
  if (Array.isArray(v)) return v.map(fresh);
  if (v && typeof v === "object") {
    return Object.fromEntries(Object.entries(v).map(([k, x]) => [k,
      /^(since|createdAt|updatedAt)$/.test(k) && /^-\d+s$/.test(x) ? new Date(clock + 1000 * parseInt(x)).toISOString() : fresh(x)]));
  }
  return v;
};
const readBody = (req) => new Promise((ok) => { let s = ""; req.on("data", (c) => { s += c; }); req.on("end", () => ok(s)); });
const server = http.createServer(async (req, res) => {
  const url = new URL(req.url, "http://127.0.0.1");
  const send = (status, body, type = "application/json; charset=utf-8", extra = {}) => {
    res.writeHead(status, {
      "Content-Type": type, "Cache-Control": "no-store", "Content-Security-Policy": CSP,
      "X-Content-Type-Options": "nosniff", "Referrer-Policy": "no-referrer", ...extra,
    });
    res.end(body);
  };
  const json = (status, obj, extra) => send(status, JSON.stringify(fresh(obj)), undefined, extra);
  const file = FILES[url.pathname];
  if (req.method === "GET" && file) {
    // The mockup is measured with a 47 px status bar and a 34 px home bar; Chromium has no safe areas.
    const safe = url.pathname === "/app.css" && (req.headers.cookie || "").includes("nx_safe=1");
    const bytes = fs.readFileSync(path.join(PAGE, file[0]));
    return send(200, safe ? bytes + "\n:root{--sat:47px;--sab:34px}\n" : bytes, file[1]);
  }
  const parts = url.pathname.split("/").slice(1).map(decodeURIComponent);
  if (req.method === "POST" && url.pathname === "/pair") {
    const body = JSON.parse((await readBody(req)) || "{}");
    if (body.code !== CODE) return json(400, { error: { code: "wrong_code", message: "The code is wrong." } });
    return json(200, { ok: true, id: "dev1" }, { "Set-Cookie": "nx_dev=1; HttpOnly; Path=/; SameSite=Strict" });
  }
  if (!(req.headers.cookie || "").includes("nx_dev=1")) {
    return json(401, { error: { code: "unauthorized", message: "This phone is not paired." } });
  }
  if (mode === "offline") return req.socket.destroy();
  if (req.method === "POST" && url.pathname === "/logout") {
    if (logoutFails) return req.socket.destroy();
    if (logoutGate) await logoutGate; // the answer, headers included, comes late
    return json(200, { ok: true }, { "Set-Cookie": "nx_dev=; Max-Age=0; Path=/" });
  }
  if (req.method === "POST" && parts[2] === "reply") {
    if (replyGate) await replyGate;
    if (replyDelay) await new Promise((done) => setTimeout(done, replyDelay));
    if (replyFail === "net") return req.socket.destroy();
    if (replyFail) return json(replyFail, { error: { code: "conflict", message: "No agent." } });
    replies.push({ id: parts[1], ...JSON.parse(await readBody(req)) });
    return json(200, { ok: true });
  }
  if (changesRoute(req, parts, { json })) return;
  if (await pushRoute(req, parts, { json, readBody })) return;
  if (await stopRoute(req, parts, { json, readBody })) return;
  if (await questionRoute(req, parts, { json, readBody })) return;
  if (await newTaskRoute(req, url, parts, { json, readBody, fixture })) return;
  const list = () => {
    const all = JSON.parse(fixture(mode === "empty" ? "tasks-empty.json" : mode === "xss" ? "tasks-xss.json" : "tasks.json"));
    return withMade(patchList ? patchList(all) : all);
  };
  if (req.method === "POST" && parts[2] === "stage") {
    stageCalls.push({ id: parts[1], ...JSON.parse((await readBody(req)) || "{}") });
    if (stageGate) await stageGate;
    if (stageFail === 409) return json(409, { error: "conflict", message: "The task no longer waits for approval." });
    if (stageFail) return json(stageFail, { error: "internal", message: "The stage could not move." });
    approved = true;
    const row = list().tasks.find((t) => t.id === parts[1]);
    return json(200, { ok: true, task: { ...row, state: "running", group: "working", waits: null, stage: "Review" } });
  }
  if (parts[0] === "tasks" && parts.length === 1) {
    listHits++;
    if (listUnauth) return json(401, { error: { code: "unauthorized", message: "This phone is not paired." } });
    if (hangList) return new Promise(() => {}); // never answers; the page must time out
    // The answer is made when the request comes in, then held: it stays old, as on a slow network.
    const snap = list(), gate = listGate; listGate = null;
    if (gate) await gate.p;
    return json(200, snap);
  }
  const id = parts[1];
  if (parts[0] === "tasks" && parts.length === 2) {
    if (detailFails > 0) { detailFails--; return json(500, { error: { code: "internal", message: "Failed." } }); }
    const own = path.join(FIX, `task-${id}.json`);
    const task = fs.existsSync(own) ? JSON.parse(fs.readFileSync(own, "utf8"))
      : { ...list().tasks.find((t) => t.id === id), files: [] };
    if (mode === "manyfiles") {
      task.files = Array.from({ length: 40 }, (_, i) => ({ name: `file-${i + 1}.md`, size: 100, modifiedAt: "2026-12-14T09:12:00Z" }));
    }
    if (task.waits === "approve" && approveDetail) task.approve = approveDetail;
    if (detailSummary) task.summary = detailSummary;
    if (detailState) task.state = detailState;
    if (detailQuestion) task.question = detailQuestion;
    if (detailPr) task.pr = detailPr;
    if (extraFile) task.files = [...(task.files || []), { name: extraFile, size: 10, modifiedAt: "2026-12-14T09:12:00Z" }];
    task.terminals = (terms && terms(id)) || task.terminals
      || [tm("1", String(task.stage || "").toLowerCase(), task.group || "idle")];
    const gate = detailGate; detailGate = null;
    if (gate) { gate.hit = true; await gate.p; } // the answer stays as made when the request came in
    return json(200, task);
  }
  const noShell = () => json(404, { error: { code: "not_found", message: "The terminal is not open." } });
  if (parts[2] === "screen" && screenGate) { // hold one read; it answers with the screen of its own time
    const gate = screenGate, body = screenAnswer(id, url);
    screenGate = null; await gate;
    return body ? json(200, body) : noShell();
  }
  if (parts[2] === "screen" && screen401) return json(401, { error: { code: "unauthorized", message: "Revoked." } });
  if (parts[2] === "screen" && screenFails > 0) return json(500, { error: { code: "internal", message: "Failed." } });
  if (parts[2] === "screen") { const body = screenAnswer(id, url); return body ? json(200, body) : noShell(); }
  if (parts[2] === "files" && fileText !== null) { // answers with the text of its own time, maybe held
    const text = fileText, gate = fileGate; fileGate = null;
    if (gate) await gate;
    return json(200, { text, truncated: fileCut });
  }
  if (parts[2] === "files") return json(200, JSON.parse(fixture(parts[3] === XSS ? "file-xss.json" : "file-spec.md.json")));
  return json(404, { error: { code: "not_found", message: "No such route." } });
});
await new Promise((ok) => server.listen(0, "127.0.0.1", ok));
const base = `http://127.0.0.1:${server.address().port}`;

/* ---------- browser helpers ---------- */
let browser = await chromium.launch();
const results = [], problems = [];
let dialogs = 0;
const check = (id, name, ok, detail = "") => {
  results.push(ok);
  console.log(`${ok ? "PASS" : "FAIL"} ${id} ${name}${detail ? ": " + detail : ""}`);
};
async function withPage(opts, fn) {
  const { width = 390, height = 844, scheme = "light", reduced = false, paired = true } = opts;
  const ctx = await browser.newContext({
    viewport: { width, height }, colorScheme: scheme, deviceScaleFactor: 2,
    reducedMotion: reduced ? "reduce" : "no-preference",
  });
  if (paired) await ctx.addCookies([{ name: "nx_dev", value: "1", url: base }]);
  if (width < 1000) await ctx.addCookies([{ name: "nx_safe", value: "1", url: base }]);
  const page = await ctx.newPage();
  page.on("dialog", (d) => { dialogs++; d.dismiss(); });
  page.on("pageerror", (e) => problems.push(`page error: ${e.message}`));
  page.on("console", (m) => { if (m.type() === "error" && !/401|404|Failed to load resource/.test(m.text())) problems.push(m.text()); });
  page.on("request", (r) => { if (!r.url().startsWith(base)) problems.push(`outside request: ${r.url()}`); });
  try { await fn(page); } finally { await ctx.close(); }
}
const settle = (page, ms = 900) => page.waitForTimeout(ms);
const front = (page, view) => page.waitForFunction((v) => document.querySelector(`[data-view=${v}]`).dataset.pos === "front", view);

/* ---------- the 7 states ---------- */
const STATES = {
  async pairing(page) {
    await page.goto(base + "/");
    await page.waitForFunction(() => document.querySelector("[data-view=list]").dataset.pos === "off");
    await front(page, "pair");
    await page.fill("#dev", "My phone");
  },
  async list(page) {
    await page.goto(base + "/");
    await page.waitForSelector("#list-main:not([hidden]) .row-li");
  },
  async task(page) {
    await STATES.list(page);
    await settle(page, 700);
    await page.click('li[data-id="T-0412"] .row');
    await page.waitForSelector(".ln-q");
    await page.waitForSelector("#chips .qchip");
  },
  async file(page) {
    await STATES.task(page);
    await page.click("[data-seg=files]");
    await page.click('[data-file="spec.md"]');
    await page.waitForFunction(() => document.querySelector("#doc").textContent.includes("Spec:"));
  },
  async offline(page) {
    mode = "offline";
    await page.goto(base + "/");
    await page.waitForSelector("#st-offline:not([hidden])");
  },
  async empty(page) {
    mode = "empty";
    await page.goto(base + "/");
    await page.waitForSelector("#st-empty:not([hidden])");
  },
  async summary(page) {
    detailSummary = SUMMARY;
    await STATES.task(page);
    await page.waitForSelector("#t-summary:not([hidden])");
  },
  async pr(page) {
    detailPr = PR;
    await STATES.task(page);
    await page.waitForSelector("#t-pr:not([hidden])");
  },
};
async function inState(name, opts, fn) {
  mode = "list"; clock = Date.now(); detailSummary = null; detailPr = null;
  await withPage({ ...opts, paired: name !== "pairing" }, async (page) => {
    await STATES[name](page);
    await settle(page, opts.settle ?? 900);
    await fn(page);
  });
  mode = "list"; detailSummary = null; detailPr = null;
}

/* ---------- shots ---------- */
fs.mkdirSync(OUT, { recursive: true });
let n = 0;
for (const name of Object.keys(STATES)) {
  n++;
  for (const scheme of ["light", "dark"]) {
    const file = path.join(OUT, `${scheme}-${n}-${name}.png`);
    await inState(name, { scheme }, (page) => page.screenshot({ path: file }));
  }
}
console.log(`shots in ${OUT}`);

/* ---------- the agent's summary in the task header (T-0505) ---------- */
for (const name of ["task", "summary"]) {
  await inState(name, {}, async (page) => {
    const m = await page.evaluate(() => {
      const e = document.querySelector("#t-summary"), r = e.getBoundingClientRect();
      const seg = document.querySelector("[data-view=task] .seg").getBoundingClientRect();
      return { hidden: e.hidden, text: e.textContent, h: r.height, bottom: r.bottom, segTop: seg.top };
    });
    const ok = name === "task" ? m.hidden && m.h === 0 && m.text === ""
      : !m.hidden && m.text === SUMMARY && m.h > 0 && m.bottom <= m.segTop;
    check("-", name === "task" ? "no summary: the line is hidden" : "summary shows above the tabs", ok, JSON.stringify(m));
  });
}

/* ---------- the pull request chip of the open task ---------- */
await inState("pr", {}, async (page) => {
  const chip = () => page.evaluate(() => {
    const a = document.querySelector("#t-pr"), seg = document.querySelector("[data-view=task] .seg");
    return { text: a.textContent, href: a.getAttribute("href"), target: a.target,
      above: a.getBoundingClientRect().bottom <= seg.getBoundingClientRect().top };
  });
  const got = await chip();
  check("-", "the open task links to its pull request, above the tabs",
    got.text === "PR #851, checks failed" && got.href === PR.url && got.target === "_blank" && got.above, JSON.stringify(got));
  detailPr = { ...PR, url: "javascript:alert(1)", checks: "passing" };
  await page.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
  await page.waitForFunction(() => /passed/.test(document.querySelector("#t-pr").textContent), null, { timeout: 6000 }).catch(() => {});
  const bad = await chip();
  check("-", "new checks show on the next read; an address that is not https is no link",
    bad.text === "PR #851, checks passed" && bad.href === null, JSON.stringify(bad));
});

/* ---------- 17: the Layout table of the spec, within 2 px ---------- */
// [selector, x, y, w, h]; null skips a value (widths that follow the text depend on the font).
const LAYOUT = {
  pairing: [[".hero", 139, 83, 112, 112], [".pair-h", 24, 217, 342, 32], [".otp", 24, 374, 342, 52],
    ["#dev", 24, 503, 342, 50], ["#pair-btn", 24, 577, 342, 50]],
  list: [[".brand", 20, 47, 254, 44], ["#hl", 20, 97, 350, 40], [".hl-sub", 20, 143, 350, 18],
    ["#meter", 20, 177, 350, 3], [".sec-needs .sec-h", 16, 202, 358, 18],
    [".sec-needs", 16, 202, 358, 268], [".sec-needs .row", 16, 227, 358, null]],
  task: [["[data-view=task] .back", 8, 47, null, 44], ["#t-title", 20, 95, 350, 23], ["#t-meta", 20, 124, 350, 22],
    ["[data-view=task] .seg", 20, 162, 350, 36], ["#composer", 0, 644, 390, 200], ["#chips", 10, 653, 370, 102],
    ["#chips .qchip", 10, 655, null, 44], [".ln", 20, null, 350, null], ["#reply", 10, 763, 322, 41], ["#send", 340, 764, 40, 40]],
};
for (const [name, rows] of Object.entries(LAYOUT)) {
  await inState(name, {}, async (page) => {
    const bad = [];
    for (const [sel, ...want] of rows) {
      const got = await page.evaluate((s) => {
        const r = document.querySelector(s).getBoundingClientRect();
        return [r.x, r.y, r.width, r.height];
      }, sel);
      want.forEach((w, i) => { if (w !== null && Math.abs(got[i] - w) > 2) bad.push(`${sel} ${"xywh"[i]} ${got[i].toFixed(1)} want ${w}`); });
    }
    if (name === "task") bad.push(...await page.evaluate(() => {
      // A terminal row is one grid row: line height 1.3 of the grid font, never wrapped (T-0498).
      const e = document.querySelector(".ln"), h = e.getBoundingClientRect().height;
      const want = 1.3 * parseFloat(getComputedStyle(e).fontSize);
      return Math.abs(h - want) > 0.5 ? [`.ln h ${h} want ${want.toFixed(2)}`] : [];
    }));
    check(17, `layout ${name} (${rows.length} rows)`, !bad.length, bad.join("; "));
  });
}

// The row table is for a row with a title of two lines (height 87): T-0388, whose id, stage and project
// widths set the x offsets. Rows sort by created time, so pick it by id. Offsets are from the row top.
await inState("list", {}, async (page) => {
  const got = await page.evaluate(() => {
    const row = document.querySelector('.sec-needs li[data-id="T-0388"] .row');
    if (!row || row.querySelector(".row-title").getBoundingClientRect().height <= 30) return null;
    const top = row.getBoundingClientRect(), box = (sel) => {
      const r = row.querySelector(sel).getBoundingClientRect();
      return { x: r.x, y: r.y - top.y, w: r.width, h: r.height };
    };
    return { row: { x: top.x, w: top.width, h: top.height }, title: box(".row-title"), wait: box(".wait"),
      tid: box(".tid"), stage: box(".stage"), proj: box(".proj") };
  });
  const bad = [], near = (name, v, want) => { if (Math.abs(v - want) > 2) bad.push(`${name} ${v.toFixed(1)} want ${want}`); };
  if (!got) bad.push("no needs-you row with a two-line title");
  else {
    near("row h", got.row.h, 87);
    near("title x", got.title.x, 32); near("title y", got.title.y, 11); near("title h", got.title.h, 39);
    // Widths follow the font: check the pill right edge and the title-to-pill gap instead.
    near("wait y", got.wait.y, 11); near("wait h", got.wait.h, 20);
    near("wait right", got.wait.x + got.wait.w, 360); near("title-wait gap", got.wait.x - (got.title.x + got.title.w), 10);
    near("tid x", got.tid.x, 32); near("stage x", got.stage.x, 85); near("proj x", got.proj.x, 134);
    for (const k of ["tid", "stage", "proj"]) {
      if (got[k].y < 56 - 2 || got[k].y > 59 + 2) bad.push(`${k} y ${got[k].y.toFixed(1)} want 56 to 59`);
      if (got[k].h < 14 - 2 || got[k].h > 20 + 2) bad.push(`${k} h ${got[k].h.toFixed(1)} want 14 to 20`);
    }
  }
  check(17, "layout list row (two-line title)", !bad.length, bad.join("; "));
});

/* ---------- 13: no outside URL, 360 and 1024 px, light and dark ---------- */
await inState("list", {}, async (page) => {
  const bad = await page.evaluate(() => [...document.querySelectorAll("[src],[href]")]
    .map((e) => e.getAttribute("src") ?? e.getAttribute("href"))
    .filter((v) => /^([a-z][a-z0-9+.-]*:|\/\/)/i.test(v)));
  check(13, "every src and href is relative", !bad.length, bad.join(", "));
});
for (const width of [360, 1024]) {
  for (const scheme of ["light", "dark"]) {
    await inState("list", { width, height: width === 360 ? 780 : 768, scheme }, async (page) => {
      const m = await page.evaluate(() => ({
        over: document.documentElement.scrollWidth - innerWidth,
        rows: document.querySelectorAll(".row-li").length,
        row: Math.round(document.querySelector(".sec-needs .row").getBoundingClientRect().width),
      }));
      check(13, `works at ${width} px, ${scheme}`, m.over <= 0 && m.rows === 7 && m.row > 300, JSON.stringify(m));
    });
  }
}

/* ---------- 18: reduced motion leaves no animation ---------- */
for (const name of Object.keys(STATES)) {
  await inState(name, { reduced: true, settle: 400 }, async (page) => {
    const m = await page.evaluate(() => ({
      n: document.getAnimations().length, m: getComputedStyle(document.documentElement).getPropertyValue("--m").trim(),
    }));
    check(18, `reduced motion, ${name}: no animations`, m.n === 0 && m.m === "0", JSON.stringify(m));
  });
}

/* ---------- 19: terminal and chip rows never scroll sideways ---------- */
for (const width of [360, 390]) {
  await inState("task", { width, height: 800 }, async (page) => {
    // Every row, a question row too, stays inside the terminal's box.
    const wide = await page.evaluate(() => {
      const t = document.querySelector("#term").getBoundingClientRect();
      const bad = [...document.querySelectorAll("#term, #chips")].filter((e) => e.scrollWidth > e.clientWidth + 1).map((e) => e.id);
      for (const e of document.querySelectorAll(".ln")) {
        const b = e.getBoundingClientRect();
        if (b.left < t.left - 1 || b.right > t.right + 1) bad.push(e.textContent.slice(0, 20));
      }
      return bad;
    });
    check(19, `terminal and chip rows at ${width} px`, !wide.length, wide.join(", "));
  });
}

/* ---------- 19b: the last file of a long list is reachable above the composer, 360 px ---------- */
mode = "manyfiles";
await withPage({ width: 360, height: 640 }, async (page) => {
  await page.goto(base + "/");
  await page.waitForSelector("#list-main:not([hidden]) .row-li");
  await settle(page, 700);
  await page.click('li[data-id="T-0412"] .row');
  await page.click("[data-seg=files]");
  await page.waitForSelector('[data-file="file-40.md"]');
  await page.evaluate(() => { const p = document.querySelector(".pane-files"); p.scrollTop = p.scrollHeight; });
  await settle(page, 300);
  const gap = await page.evaluate(() => document.querySelector("#composer").getBoundingClientRect().top
    - document.querySelector('[data-file="file-40.md"]').getBoundingClientRect().bottom);
  await page.click('[data-file="file-40.md"]', { timeout: 3000 }).catch(() => {});
  const opened = await page.evaluate(() => !!document.querySelector("#f-name")?.textContent.includes("file-40.md"));
  check(19, "last file above the composer, 360 px", gap >= 0 && opened, `gap ${gap.toFixed(1)} px, opened ${opened}`);
});
mode = "list";

/* ---------- 24: server text shows as text, never as markup ---------- */
mode = "xss";
await withPage({}, async (page) => {
  await page.goto(base + "/");
  await page.waitForSelector("#list-main:not([hidden]) .row-li");
  const title = await page.evaluate(() => document.querySelector('li[data-id="T-0501"] .row-title').textContent);
  await page.click('li[data-id="T-0501"] .row');
  await page.click("[data-seg=files]");
  await page.waitForSelector(".fname");
  const name = await page.evaluate(() => document.querySelector(".fname").textContent);
  await page.click("[data-file]");
  await page.waitForFunction(() => document.querySelector("#doc").textContent.includes("<script>"));
  const m = await page.evaluate(() => ({
    imgs: document.querySelectorAll("img").length, scripts: document.querySelectorAll("script").length,
    doc: document.querySelector("#doc").textContent, fname: document.querySelector("#f-name").textContent,
    summary: document.querySelector("#t-summary").textContent, bolds: document.querySelectorAll("#t-summary *").length,
  }));
  await settle(page, 300);
  check(24, "title, file name and summary show as text, no element made", title === XSS && name === XSS && m.fname === XSS
    && m.imgs === 0 && m.scripts === 21 && m.doc.includes("<script>alert(1)</script>") && dialogs === 0
    && m.summary === "<b>x</b> done." && m.bolds === 0,
  JSON.stringify({ title, name, ...m, dialogs }));
});
mode = "list";

/* ---------- sign out: a failed logout is an error, not a success ---------- */
await inState("list", {}, async (page) => {
  logoutFails = true;
  await page.click("#logout");
  await page.click("#sh-yes");
  await page.waitForFunction(() => /Try again/.test(document.querySelector("#sh-note").textContent));
  const open = await page.evaluate(() => document.querySelector("#scrim").dataset.on === "true");
  await page.reload();
  await page.waitForSelector("#list-main:not([hidden]) .row-li");
  check("-", "failed logout shows an error, keeps the session, and a reload still lists tasks", open);
  logoutFails = false;
  await page.click("#logout");
  await page.click("#sh-yes");
  await front(page, "pair");
  check("-", "a confirmed logout shows pairing", true);
});
logoutFails = false;

/* ---------- arrival banners: newest of several, and after Back ---------- */
const needs = (...ids) => (all) => {
  for (const t of all.tasks) {
    if (ids.includes(t.id)) Object.assign(t, { state: "needs-input", group: "needs-you" });
    else if (t.id === "T-0412" && ids.includes("-T-0412")) Object.assign(t, { state: "running", group: "working" });
  }
  return all;
};
// Visible means on, with the id as its target and every id in `named` in its text (a hidden banner keeps its text).
const bannerShows = (page, id, named = [id]) => page.waitForFunction(([want, ids]) => {
  const t = document.querySelector("#toast");
  return t.dataset.on === "true" && t.dataset.id === want && document.querySelector("#toast-t").textContent.length > 0
    && ids.every((x) => document.querySelector("#toast-d").textContent.includes(x) || document.querySelector("#toast-t").textContent.includes(x));
}, [id, named], { timeout: 4000 }).then(() => true, () => false);
const repoll = (page) => page.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
await inState("list", {}, async (page) => {
  patchList = needs("T-0409", "T-0454");
  await repoll(page);
  const many = await bannerShows(page, "T-0454");
  const text = await page.evaluate(() => document.querySelector("#toast-t").textContent);
  check("-", "two arrivals in one poll: one banner for the newest task", many && text === "2 tasks need you", text);
  patchList = null;
});
await inState("list", {}, async (page) => {
  await page.click('li[data-id="T-0412"] .row');
  await page.waitForSelector(".ln-q");
  await page.click("[data-view=task] .back");
  await settle(page, 700);
  // The task is left, but S.cur still points at it: it must leave the needs-you list and come back.
  patchList = needs("-T-0412");
  await repoll(page);
  await settle(page, 600);
  patchList = needs();
  await repoll(page);
  check("-", "after Back, the same task needing you again gets a banner", await bannerShows(page, "T-0412"));
  patchList = null;
});

/* ---------- a reopened task that went back to Working drops its chips and digit ---------- */
await inState("list", {}, async (page) => {
  // Only the polls this test asks for may run: the 5 s timer must not touch the pane key.
  await page.evaluate(() => Object.defineProperty(document, "hidden", { get: () => !window.__go, configurable: true }));
  const poll = async () => {
    const got = page.waitForResponse((r) => /\/tasks(\?|$)/.test(r.url()));
    await page.evaluate(() => { window.__go = true; document.dispatchEvent(new Event("visibilitychange")); window.__go = false; });
    await got; await settle(page, 400);
  };
  const open = async () => { await page.click('li[data-id="T-0412"] .row'); };
  patchList = needs("-T-0412");
  await poll();
  await open(); // opened while Working
  await settle(page, 600);
  await poll(); // a completed list poll at task depth records the pane key
  await page.click("[data-view=task] .back");
  await settle(page, 700);
  patchList = null; // Needs you again
  await poll();
  await open();
  await page.waitForSelector("#chips [data-q]");
  await page.click("#chips [data-q] >> nth=0");
  const picked = await page.evaluate(() => document.querySelector("#reply").value);
  patchList = needs("-T-0412"); // Working again, same screen text
  await poll();
  await page.waitForFunction(() => !document.querySelector("#chips .qchip"), null, { timeout: 4000 }).catch(() => {});
  const got = await page.evaluate(() => ({
    chips: document.querySelectorAll("#chips .qchip").length,
    v: document.querySelector("#reply").value, off: document.querySelector("#send").disabled,
  }));
  check("-", "a reopened task back to Working drops the chips, clears the digit and disables Send",
    picked !== "" && got.chips === 0 && got.v === "" && got.off, JSON.stringify({ picked, got }));
  patchList = null;
});

/* ---------- a batch banner never covers an announced row, also one a scroll brings into view ---------- */
// Three rows arrive together. The viewport is cut so the first sits in the top banner spot, the second in the
// bottom spot and the third just below the view; clearing the second then brings the third under the banner.
// The view here is the list above the tab bar, so the viewport grows by the bar.
const barH = (page) => page.evaluate(() => innerHeight - document.querySelector("#tabbar").getBoundingClientRect().top);
const trio = ["T-0409", "T-0454", "T-0412"];
await inState("list", { height: 520 }, async (page) => {
  const rel = () => page.evaluate((ids) => {
    const sc = document.querySelector("#list-scroll"), s0 = sc.getBoundingClientRect().top;
    return ids.map((id) => {
      const r = document.querySelector(`li[data-id="${id}"]`).getBoundingClientRect();
      return [r.top - s0 + sc.scrollTop, r.height];
    }).sort((x, y) => x[0] - y[0]);
  }, trio);
  // T-0412 already needs input in tasks.json: start all three in Working so each one is announced.
  const working = (all) => {
    for (const t of all.tasks) if (trio.includes(t.id)) Object.assign(t, { state: "running", group: "working" });
    return all;
  };
  patchList = working;
  await repoll(page);
  await page.waitForFunction((ids) => ids.every((id) => document.querySelector(`li[data-id="${id}"] .row`)?.dataset.s === "working"), trio, { timeout: 4000 });
  patchList = needs(...trio);
  await repoll(page);
  await bannerShows(page, "T-0454");
  await settle(page, 900);
  const fin = await rel(), [[o0], [o1, h1]] = fin; // final places once sorted into Needs you
  patchList = working;
  await repoll(page);
  await page.waitForFunction((ids) => ids.every((id) => document.querySelector(`li[data-id="${id}"] .row`)?.dataset.s === "working"), trio, { timeout: 4000 });
  await page.evaluate(() => document.querySelector("#list-scroll").dispatchEvent(new PointerEvent("pointerdown", { bubbles: true })));
  await page.setViewportSize({ width: 390, height: Math.round(o1 + h1 - (o0 - 8) + await barH(page)) });
  await settle(page, 300);
  await page.evaluate((y) => { document.querySelector("#list-scroll").scrollTop = y; }, o0 - 8);
  // Rows move to their sorted places on the poll, so check against those: offset minus the scroll position.
  const spots = await page.evaluate(([y0, y1, y2]) => {
    const t = document.querySelector("#toast"), keep = t.dataset.at, top = document.querySelector("#list-scroll").scrollTop;
    const rows = [y0, y1, y2].map(([a, h]) => [a - top, a + h - top]);
    t.style.transition = "none"; // a running transform transition would measure the old spot
    const out = ["top", "bottom"].map((at) => {
      t.dataset.at = at;
      const b = t.getBoundingClientRect();
      return rows.some(([ra, rb]) => rb > b.top && ra < b.bottom);
    });
    t.dataset.at = keep;
    t.style.transition = "";
    const floor = document.querySelector("#tabbar").getBoundingClientRect().top;
    return { out, below: rows.filter(([ra]) => ra >= floor).length, rows };
  }, fin);
  await page.waitForFunction(() => document.querySelector("#toast").dataset.on === "false", null, { timeout: 4000 });
  // Measured before the second poll: placing the banner scrolls the list at once.
  const top0 = await page.evaluate(() => document.querySelector("#list-scroll").scrollTop);
  patchList = needs(...trio);
  await repoll(page);
  // A banner that is on again and names all three tasks: the first one was hidden, so it cannot be mistaken for this.
  await page.waitForFunction((ids) => {
    const t = document.querySelector("#toast");
    return t.dataset.on === "true" && ids.every((id) => document.querySelector("#toast-d").textContent.includes(id));
  }, trio, { timeout: 4000 });
  const probe = () => page.evaluate((ids) => {
    const b = document.querySelector("#toast").getBoundingClientRect();
    return ids.map((id) => {
      const r = document.querySelector(`li[data-id="${id}"]`).getBoundingClientRect();
      return r.bottom > 0 && r.top < document.querySelector("#tabbar").getBoundingClientRect().top && r.bottom > b.top && r.top < b.bottom && r.right > b.left && r.left < b.right;
    });
  }, trio);
  const banner = await page.evaluate(() => document.querySelector("#toast-d").textContent);
  const marks = [];
  for (const ms of [200, 700]) { await settle(page, ms); marks.push(await probe()); }
  const top1 = await page.evaluate(() => document.querySelector("#list-scroll").scrollTop);
  const newest = await page.evaluate(() => document.querySelector("#toast").dataset.id);
  await page.click("#toast");
  await front(page, "task");
  const opened = await page.evaluate(() => document.querySelector("#f-id").textContent);
  check("-", "a batch banner stays clear of all three announced rows after the list scrolls, and a tap opens the newest task",
    trio.every((id) => banner.includes(id)) && top1 > top0 && spots.out.every(Boolean) && spots.below >= 1 && marks.every((m) => m.every((hit) => !hit)) && opened === newest && opened === "T-0454",
    JSON.stringify({ spots, marks, banner, top0, top1, newest, opened }));
  patchList = null;
});

/* ---------- a poll that renames or reorders announced tasks updates the visible banner ---------- */
const bannerText = (page) => page.evaluate(() => ({
  on: document.querySelector("#toast").dataset.on, t: document.querySelector("#toast-t").textContent,
  d: document.querySelector("#toast-d").textContent, live: document.querySelector("#toast-live").textContent,
}));
await inState("list", {}, async (page) => {
  patchList = needs("T-0454");
  await repoll(page);
  await bannerShows(page, "T-0454");
  const before = (await bannerText(page)).d;
  patchList = (all) => {
    needs("T-0454")(all);
    Object.assign(all.tasks.find((t) => t.id === "T-0454"), { title: "Renamed while shown" });
    return all;
  };
  await repoll(page);
  await page.waitForFunction(() => document.querySelector("#toast-d").textContent === "Renamed while shown", null, { timeout: 4000 }).catch(() => {});
  const got = await bannerText(page);
  check("-", "a rename while the single-task banner is visible updates its title and live region, and the banner stays on",
    before !== got.d && got.on === "true" && got.d === "Renamed while shown" && got.live === "T-0454 needs you: Renamed while shown", JSON.stringify({ before, got }));
  patchList = null;
});
await inState("list", {}, async (page) => {
  const ago = (s) => new Date(Date.now() - 1000 * s).toISOString();
  const order = (since) => (all) => {
    needs("T-0409", "T-0454", "T-0412")(all);
    for (const t of all.tasks) if (since[t.id]) t.since = ago(since[t.id]);
    return all;
  };
  patchList = (all) => {
    for (const t of all.tasks) if (trio.includes(t.id)) Object.assign(t, { state: "running", group: "working" });
    return all;
  };
  await repoll(page);
  await page.waitForFunction((ids) => ids.every((id) => document.querySelector(`li[data-id="${id}"] .row`)?.dataset.s === "working"), trio, { timeout: 4000 });
  patchList = order({ "T-0454": 1, "T-0412": 20, "T-0409": 40 });
  await repoll(page);
  await bannerShows(page, "T-0454", trio);
  const first = await bannerText(page);
  patchList = order({ "T-0454": 1, "T-0412": 40, "T-0409": 20 });
  await repoll(page);
  await page.waitForFunction(() => document.querySelector("#toast-d").textContent === "T-0454, T-0409, T-0412", null, { timeout: 4000 }).catch(() => {});
  const got = await bannerText(page);
  const rowsOrder = await page.evaluate(() => [...document.querySelectorAll("#list-scroll li[data-id]")].map((li) => li.dataset.id).filter((id) => ["T-0409", "T-0454", "T-0412"].includes(id)));
  // T-0513: rows sort newest created first (fixture createdAt), so a new wait time does not move them.
  check("-", "a refresh that moves T-0409 ahead of T-0412 keeps T-0454 first and shows that order in the banner and live region, and the rows stay newest created first",
    first.d === "T-0454, T-0412, T-0409" && got.d === "T-0454, T-0409, T-0412" && got.live === "3 tasks need you: T-0454, T-0409, T-0412"
      && got.on === "true" && rowsOrder.join() === "T-0454,T-0412,T-0409", JSON.stringify({ first, got, rowsOrder }));
  patchList = null;
});

/* ---------- a task added to an existing project plays the row entrance, with normal and reduced motion ---------- */
for (const reduced of [false, true]) {
  await inState("list", { reduced }, async (page) => {
    const project = await page.evaluate(() => document.querySelector('li[data-id="T-0454"]').closest("section, .sec").querySelector(".sec-h span").textContent);
    patchList = (all) => {
      const base = all.tasks.find((t) => t.id === "T-0454");
      all.tasks.push({ ...base, id: "T-0999", title: "Brand new task", state: "running", group: "working" });
      return all;
    };
    await page.evaluate(() => {
      window.__in = [];
      new MutationObserver((ms) => ms.forEach((m) => {
        const li = m.target;
        if (li.dataset && li.dataset.id === "T-0999") window.__in.push(li.className);
      })).observe(document.body, { attributes: true, subtree: true, attributeFilter: ["class"] });
    });
    await repoll(page);
    await page.waitForSelector('li[data-id="T-0999"]', { timeout: 4000 });
    await settle(page, 100);
    const seen = await page.evaluate(() => window.__in);
    const played = seen.some((c) => /\bin\b/.test(c));
    check("-", `a new task in the existing project ${project} plays Row in with ${reduced ? "reduced" : "normal"} motion`,
      played === !reduced, JSON.stringify({ seen }));
    patchList = null;
  });
}

/* ---------- the last arrival at the scroll limit: nothing follows it, the banner still clears it ---------- */
// Same set-up as the trio: the first arrival sits in the top banner spot and the last in the bottom spot, so both
// spots are blocked before placement. The page then has to take the bottom spot, scroll and reserve the padding.
// Rows sort newest created first, so T-0454 gets the oldest created time to be the last row.
await inState("list", { height: 520 }, async (page) => {
  const pair = ["T-0409", "T-0454"], oldest = new Date(Date.now() - 1000 * 200000).toISOString();
  const ends = (all) => {
    all.tasks = all.tasks.filter((t) => t.id !== "T-0395" && t.id !== "T-0450"); // no project section after T-0454
    for (const t of all.tasks) if (t.id === "T-0454") t.createdAt = oldest;
    return all;
  };
  const working = (all) => {
    for (const t of ends(all).tasks) if (pair.includes(t.id)) Object.assign(t, { state: "running", group: "working" });
    return all;
  };
  const rel = () => page.evaluate((ids) => {
    const sc = document.querySelector("#list-scroll"), s0 = sc.getBoundingClientRect().top;
    return ids.map((id) => {
      const r = document.querySelector(`li[data-id="${id}"]`).getBoundingClientRect();
      return [r.top - s0 + sc.scrollTop, r.height];
    }).sort((x, y) => x[0] - y[0]);
  }, pair);
  const allWorking = (ids) => page.waitForFunction((want) => want.every((id) => document.querySelector(`li[data-id="${id}"] .row`)?.dataset.s === "working"), ids, { timeout: 4000 });
  // Straight from the fixture to the filtered Needs you list: both removed rows gone, both announced rows waiting, banner up.
  const removedGone = () => page.waitForFunction(() => !document.querySelector('li[data-id="T-0395"]') && !document.querySelector('li[data-id="T-0450"]'), null, { timeout: 4000 });
  const inNeeds = () => page.waitForFunction((ids) => ids.every((id) => document.querySelector(`li[data-id="${id}"] .row`)?.dataset.s === "needs"), pair, { timeout: 4000 });
  patchList = (all) => needs(...pair)(working(all));
  await repoll(page);
  await removedGone();
  await inNeeds();
  if (!await bannerShows(page, "T-0454", pair)) throw new Error("no visible banner naming both rows");
  await settle(page, 900);
  const fin = await rel(), [[o0], [o1, h1]] = fin; // final places once sorted into Needs you
  patchList = working;
  await repoll(page);
  await allWorking(pair);
  await page.evaluate(() => document.querySelector("#list-scroll").dispatchEvent(new PointerEvent("pointerdown", { bubbles: true })));
  await page.setViewportSize({ width: 390, height: Math.round(o1 + h1 - (o0 - 8) + await barH(page)) });
  await settle(page, 300);
  await page.evaluate((y) => { document.querySelector("#list-scroll").scrollTop = y; }, o0 - 8);
  await page.waitForFunction(() => document.querySelector("#toast").dataset.on === "false", null, { timeout: 4000 });
  const before = await page.evaluate(([y0, y1]) => {
    const t = document.querySelector("#toast"), keep = t.dataset.at, top = document.querySelector("#list-scroll").scrollTop;
    const rows = [y0, y1].map(([a, h]) => [a - top, a + h - top]);
    t.style.transition = "none"; // a running transform transition would measure the old spot
    const out = ["top", "bottom"].map((at) => {
      t.dataset.at = at;
      const b = t.getBoundingClientRect();
      return rows.some(([ra, rb]) => rb > b.top && ra < b.bottom);
    });
    t.dataset.at = keep;
    t.style.transition = "";
    return out;
  }, fin);
  patchList = (all) => needs(...pair)(working(all));
  await repoll(page);
  await page.waitForFunction((ids) => {
    const t = document.querySelector("#toast");
    return t.dataset.on === "true" && ids.every((id) => document.querySelector("#toast-d").textContent.includes(id));
  }, pair, { timeout: 4000 });
  await settle(page, 700);
  const got = await page.evaluate(() => {
    const sc = document.querySelector("#list-scroll"), t = document.querySelector("#toast");
    const lis = [...sc.querySelectorAll("li[data-id]")], last = lis[lis.length - 1], r = last.getBoundingClientRect();
    const b = t.getBoundingClientRect();
    return {
      id: last.dataset.id, at: t.dataset.at, limit: sc.scrollHeight - sc.clientHeight - sc.scrollTop,
      inset: innerHeight - r.bottom, bar: document.querySelector("#tabbar").getBoundingClientRect().top - r.bottom,
      cover: r.bottom > b.top && r.top < b.bottom,
    };
  });
  check("-", "the last arrival at the scroll limit: both spots blocked, the banner goes to the bottom, the list scrolls to its limit and clears T-0454, the tab bar and the home inset",
    before.every(Boolean) && got.id === "T-0454" && got.at === "bottom" && got.limit <= 2 && got.inset >= 34 && got.bar >= 0 && !got.cover,
    JSON.stringify({ before, ...got }));
  patchList = null;
});

/* ---------- a poll that only moves the announced row: the banner leaves its old place ---------- */
// One announced row. Only its created time changes (rows sort newest created first), so it sorts into the old
// banner rectangle. Without placement the banner would stay there, so the final check fails when the placement
// call is removed.
await inState("list", { height: 520 }, async (page) => {
  const id = "T-0454";
  const since = (secs) => (all) => {
    for (const t of needs(id)(all).tasks) if (t.id === id) t.createdAt = new Date(Date.now() - 1000 * secs).toISOString();
    return all;
  };
  const rowState = (s) => page.waitForFunction(([i, want]) => document.querySelector(`li[data-id="${i}"] .row`)?.dataset.s === want, [id, s], { timeout: 4000 });
  // Row top in list content, without a FLIP transform that may still run.
  const offset = () => page.evaluate((i) => {
    const sc = document.querySelector("#list-scroll"), li = document.querySelector(`li[data-id="${i}"]`);
    const dy = new DOMMatrix(getComputedStyle(li).transform).m42, r = li.getBoundingClientRect();
    return [r.top - dy - sc.getBoundingClientRect().top + sc.scrollTop, r.height];
  }, id);
  const spots = [];
  for (const secs of [1, 200000]) {
    patchList = since(secs);
    await repoll(page);
    await rowState("needs");
    await settle(page, 700);
    spots.push({ secs, off: (await offset())[0] });
  }
  spots.sort((a, b) => a.off - b.off);
  const [from, to] = spots;
  if (to.off - from.off < 40) throw new Error("the created time does not move the row: " + JSON.stringify(spots));
  patchList = (all) => { for (const t of all.tasks) if (t.id === id) Object.assign(t, { state: "running", group: "working" }); return all; };
  await repoll(page);
  await rowState("working");
  patchList = since(from.secs);
  await repoll(page);
  if (!await bannerShows(page, id)) throw new Error("no banner for the announced row");
  await settle(page, 300);
  const old = await page.evaluate((y) => {
    const sc = document.querySelector("#list-scroll"), b = document.querySelector("#toast").getBoundingClientRect();
    sc.scrollTop = sc.getBoundingClientRect().top + y - b.top - 4; // the row's later place is under the banner
    return { at: document.querySelector("#toast").dataset.at, top: b.top, bottom: b.bottom, scroll: sc.scrollTop, lt: sc.getBoundingClientRect().top };
  }, to.off);
  const [, h] = await offset();
  const rowTop = old.lt + to.off - old.scroll;
  const overlapped = rowTop + h > old.top && rowTop < old.bottom;
  patchList = since(to.secs);
  await repoll(page);
  await page.waitForFunction(([want]) => {
    const sc = document.querySelector("#list-scroll"), li = document.querySelector('li[data-id="T-0454"]');
    const dy = new DOMMatrix(getComputedStyle(li).transform).m42;
    return Math.abs(li.getBoundingClientRect().top - dy - sc.getBoundingClientRect().top + sc.scrollTop - want) < 2;
  }, [to.off], { timeout: 4000 });
  await settle(page, 300);
  const now = await page.evaluate((i) => {
    const t = document.querySelector("#toast"), b = t.getBoundingClientRect();
    const r = document.querySelector(`li[data-id="${i}"]`).getBoundingClientRect();
    return { on: t.dataset.on, at: t.dataset.at, cover: r.bottom > b.top && r.top < b.bottom };
  }, id);
  check("-", "a poll that only moves the announced row puts the banner where it does not cover it",
    overlapped && now.on === "true" && !now.cover, JSON.stringify({ from, to, old, overlapped, now }));
  patchList = null;
});

/* ---------- a scroll or a resize with no poll: the banner leaves a row that moved under it ---------- */
// One visible banner, no repoll after it. Scroll (momentum has no pointerdown) puts the row under the banner;
// then a shorter viewport lifts a bottom banner onto the row. Both must clear, and the 4 s expiry must not restart.
await inState("list", { height: 700 }, async (page) => {
  const id = "T-0454";
  // Eight Working rows after it, so the list can scroll far enough to put the row under the top banner.
  // The oldest created time makes it the last needs-you row (rows sort newest created first), so the banner starts at the top.
  patchList = (all) => {
    needs(id)(all);
    for (const t of all.tasks) if (t.id === id) t.createdAt = new Date(Date.now() - 1000 * 200000).toISOString();
    const base = all.tasks.find((t) => t.id === "T-0409");
    for (let n = 0; n < 8; n++) all.tasks.push({ ...base, id: `T-09${n}0`, title: `Filler ${n}` });
    return all;
  };
  // The page clock times the banner: on at the first "true", off at the next "false".
  await page.evaluate(() => {
    const t = document.querySelector("#toast");
    window.__toast = {};
    new MutationObserver(() => {
      const w = window.__toast, now = performance.now();
      if (t.dataset.on === "true" && w.on === undefined) w.on = now;
      if (t.dataset.on === "false" && w.on !== undefined && w.off === undefined) w.off = now;
    }).observe(t, { attributes: true, attributeFilter: ["data-on"] });
  });
  await repoll(page);
  if (!await bannerShows(page, id)) throw new Error("no banner for the announced row");
  await settle(page, 300);
  const rects = () => page.evaluate((i) => {
    const t = document.querySelector("#toast"), b = t.getBoundingClientRect();
    const li = document.querySelector(`li[data-id="${i}"]`), r = li.getBoundingClientRect();
    return { on: t.dataset.on, at: t.dataset.at, bt: b.top, bb: b.bottom, rt: r.top, rb: r.bottom, cover: r.bottom > b.top && r.top < b.bottom };
  }, id);
  const clear = () => page.waitForFunction((i) => {
    const b = document.querySelector("#toast").getBoundingClientRect(), r = document.querySelector(`li[data-id="${i}"]`).getBoundingClientRect();
    return !(r.bottom > b.top && r.top < b.bottom);
  }, id, { timeout: 3000 });
  // Scroll: the row slides under the banner, as in a fling that goes on after the arrival.
  const before = await rects();
  const range = await page.evaluate(() => { const sc = document.querySelector("#list-scroll"); return sc.scrollHeight - sc.clientHeight - sc.scrollTop; });
  if (range < 200) throw new Error("the list cannot scroll far enough for the row to reach the banner: " + range);
  const forced = await page.evaluate(([i, y]) => {
    const sc = document.querySelector("#list-scroll"), li = document.querySelector(`li[data-id="${i}"]`);
    sc.scrollTop += li.getBoundingClientRect().top - y;
    const b = document.querySelector("#toast").getBoundingClientRect(), r = li.getBoundingClientRect();
    return r.bottom > b.top && r.top < b.bottom;
  }, [id, before.bt + 4]);
  await clear().catch(() => {});
  const afterScroll = await rects();
  check("-", "a scroll with no poll moves the visible banner off the row that slid under it",
    forced && afterScroll.on === "true" && !afterScroll.cover, JSON.stringify({ before, forced, afterScroll }));
  // Resize: a bottom banner rises with the shorter viewport; put the row just above it first.
  if (afterScroll.at !== "bottom") throw new Error("the resize case needs a bottom banner: " + JSON.stringify(afterScroll));
  await page.evaluate(([i, y]) => {
    const sc = document.querySelector("#list-scroll");
    sc.scrollTop += document.querySelector(`li[data-id="${i}"]`).getBoundingClientRect().bottom - y;
  }, [id, afterScroll.bt - 4]);
  await settle(page, 100);
  const pre = await rects();
  const shorter = 700 - Math.round(pre.bb - pre.bt) - 60;
  // Without a move, the lifted banner would sit on the row: prove the resize is a real overlap case.
  const liftedTop = pre.bt - (700 - shorter);
  if (!(pre.rb > liftedTop && pre.rt < liftedTop + (pre.bb - pre.bt))) throw new Error("the resize would not overlap: " + JSON.stringify({ pre, liftedTop }));
  await page.setViewportSize({ width: 390, height: shorter });
  await clear().catch(() => {});
  const afterResize = await rects();
  await page.waitForFunction(() => window.__toast.off !== undefined, null, { timeout: 6000 });
  const ended = await page.evaluate(() => window.__toast.off - window.__toast.on);
  check("-", "a resize with no poll moves the visible banner off the row, and the expiry does not restart",
    !pre.cover && afterResize.on === "true" && !afterResize.cover && ended > 3800 && ended < 4000 + 250,
    JSON.stringify({ pre, afterResize, ended }));
  patchList = null;
});

/* ---------- a switch that is pending when the user leaves task depth or the destination ends ---------- */
// The 160 ms swap callback is held here, so the leave always happens before it runs, whatever the network speed.
for (const [name, act, took] of [
  ["a file opens during the fade", (page) => page.evaluate(() => document.querySelector("[data-file]").click()),
    (page) => page.waitForFunction(() => document.querySelector("#doc").textContent !== "Loading...", null, { timeout: 4000 })],
  ["the destination ends during the fade", async (page) => {
    patchList = (all) => { all.tasks = all.tasks.filter((t) => t.id !== "T-0454"); return all; };
    await page.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
  }, (page) => page.waitForFunction(() => !document.querySelector('li[data-id="T-0454"]'), null, { timeout: 4000 })],
]) {
  await inState("list", {}, async (page) => {
    await page.click('li[data-id="T-0412"] .row');
    await page.waitForSelector("[data-seg=files]");
    await page.click("[data-seg=files]");
    await page.waitForSelector("#files [data-file]");
    patchList = needs("T-0454");
    await repoll(page);
    const shown = await bannerShows(page, "T-0454");
    await page.evaluate(() => {
      const real = window.setTimeout;
      window.__held = [];
      window.__real = real;
      window.setTimeout = (fn, ms, ...a) => (ms === 160 ? window.__held.push(() => fn(...a)) : real(fn, ms, ...a));
    });
    await page.evaluate(() => document.querySelector("#toast").click());
    const started = await page.waitForFunction(() => window.__held.length === 1 && document.querySelectorAll(".swap-out").length > 0, null, { timeout: 4000 }).then(() => true, () => false);
    await act(page);
    const applied = await took(page).then(() => true, () => false);
    await page.evaluate(() => { window.setTimeout = window.__real; window.__held.forEach((f) => f()); });
    await settle(page, 600);
    const seen = await page.evaluate(() => ({
      id: document.querySelector("#f-id").textContent, parts: document.querySelectorAll(".swap-out").length,
      doc: document.querySelector("#doc").textContent,
    }));
    check("-", `a pending switch never puts the destination's name on the open task: ${name}`,
      shown && started && applied && seen.id === "T-0412" && seen.parts === 0 && seen.doc !== "Loading...",
      JSON.stringify({ shown, started, applied, ...seen }));
    patchList = null;
  });
}

/* ---------- the announced task leaves before the tap, with a file open ---------- */
for (const [name, waiting, left] of [["the only announced task", ["T-0454"], ["T-0454"]], ["the newest of two", ["T-0409", "T-0454"], null]]) {
  await inState("list", {}, async (page) => {
    await page.click('li[data-id="T-0412"] .row');
    await page.waitForSelector("[data-seg=files]");
    await page.click("[data-seg=files]");
    await page.click("#files [data-file] >> nth=0");
    await page.waitForFunction(() => document.querySelector("#doc").textContent !== "Loading...", null, { timeout: 4000 });
    patchList = needs(...waiting);
    await repoll(page);
    await page.waitForFunction(() => document.querySelector("#toast").dataset.on === "true", null, { timeout: 4000 });
    const first = await page.evaluate(() => document.querySelector("#toast").dataset.id);
    const other = left ? null : waiting.find((id) => id !== first);
    const gone = left || [first];
    patchList = (all) => { all.tasks = all.tasks.filter((t) => !gone.includes(t.id)); return needs(...waiting)(all); };
    await repoll(page);
    await page.waitForFunction((id) => !document.querySelector(`li[data-id="${id}"]`), first, { timeout: 4000 });
    const after = await page.evaluate(() => ({ on: document.querySelector("#toast").dataset.on, id: document.querySelector("#toast").dataset.id }));
    if (after.on === "true") await page.evaluate(() => document.querySelector("#toast").click());
    await settle(page, 600);
    const seen = await page.evaluate(() => ({
      id: document.querySelector("#f-id").textContent,
      file: document.querySelector("[data-view=file]").dataset.pos,
      task: document.querySelector("[data-view=task]").dataset.pos,
    }));
    const ok = other
      ? after.on === "true" && after.id === other && seen.id === other && seen.task === "front"
      : after.on === "false" && seen.id === "T-0412" && seen.file === "front"
        && await page.evaluate(() => document.querySelector("#doc").textContent !== "Loading...");
    check("-", `a banner whose task left before the tap never closes the open file: ${name}`, ok, JSON.stringify({ first, after, seen }));
    patchList = null;
  });
}

/* ---------- a failed reply keeps its error and draft without focus ---------- */
for (const fail of [409, "net"]) {
  await inState("list", {}, async (page) => {
    await page.click('li[data-id="T-0412"] .row');
    await page.waitForSelector(".ln-q");
    await page.fill("#reply", "go on");
    replyFail = fail;
    await page.click("#send");
    await page.waitForFunction(() => document.querySelector("#send").dataset.state === "idle" && document.querySelector("#composer").hasAttribute("data-err"));
    await page.evaluate(() => document.activeElement.blur());
    const seen = await page.evaluate(() => {
      const n = document.querySelector("#note");
      return { shown: n.offsetParent !== null && n.textContent.length > 0, draft: document.querySelector("#reply").value };
    });
    check("-", `a ${fail} reply keeps the error and the draft visible after focus leaves`, seen.shown && seen.draft === "go on", JSON.stringify(seen));
    replyFail = null;
  });
}

/* ---------- a reply over the limit is kept whole and not sent (M326) ---------- */
await inState("list", {}, async (page) => {
  await page.click('li[data-id="T-0412"] .row');
  await page.waitForSelector(".ln-q");
  const read = () => page.evaluate(() => ({ len: document.querySelector("#reply").value.length,
    off: document.querySelector("#send").disabled, note: document.querySelector("#note").textContent,
    cnt: document.querySelector("#cnt").textContent }));
  await page.fill("#reply", "x".repeat(4001));
  const over = await read();
  await page.fill("#reply", ` ${"x".repeat(4000)}\n`);
  const fits = await read();
  check("-", "a 4001-letter reply stays whole with its count and Send off; 4000 after trim can be sent",
    over.len === 4001 && over.off && over.note === "Too long to send" && over.cnt === "4001 / 4000"
    && !fits.off && fits.cnt === "4000 / 4000", JSON.stringify({ over, fits }));
});

/* ---------- a slow reply never touches the next task opened ---------- */
for (const fail of [null, 409]) {
  await inState("list", {}, async (page) => {
    await page.click('li[data-id="T-0412"] .row');
    await page.waitForSelector(".ln-q");
    await page.fill("#reply", "go on");
    replyDelay = 600; replyFail = fail;
    await page.click("#send");
    await page.click("#back-task");
    await page.click('li[data-id="T-0431"] .row');
    await settle(page, 1000);
    const seen = await page.evaluate(() => ({
      readOnly: document.querySelector("#reply").readOnly, state: document.querySelector("#send").dataset.state,
      err: document.querySelector("#composer").hasAttribute("data-err"), id: document.querySelector("#f-id").textContent,
    }));
    check("-", `a slow ${fail || "ok"} reply leaves the next task's composer alone`,
      !seen.readOnly && seen.state === "idle" && !seen.err && seen.id === "T-0431", JSON.stringify(seen));
    replyDelay = 0; replyFail = null;
  });
}

/* ---------- a failure reported while the reply is in flight stays in Needs you ---------- */
await inState("list", {}, async (page) => {
  await page.click('li[data-id="T-0412"] .row');
  await page.waitForSelector(".ln-q");
  await page.fill("#reply", "go on");
  replyDelay = 1500;
  await page.click("#send");
  patchList = (all) => {
    for (const t of all.tasks) if (t.id === "T-0412") Object.assign(t, { state: "failed", group: "needs-you", updatedAt: new Date(Date.now() + 1000).toISOString() });
    return all;
  };
  await repoll(page);
  await settle(page, 2200);
  const meta = await page.evaluate(() => document.querySelector("#t-meta").textContent);
  check("-", "a reply that lands after a poll reported a failure keeps the task in Needs you", /waiting/i.test(meta), meta);
  replyDelay = 0; patchList = null;
});

/* ---------- a poll refreshes the open task's stage and the Next waiting chip ---------- */
await inState("list", {}, async (page) => {
  await page.click('li[data-id="T-0454"] .row');
  await page.waitForSelector("#t-meta .stage");
  patchList = (all) => {
    Object.assign(all.tasks.find((t) => t.id === "T-0454"), { stage: "Review", title: "Renamed loader" });
    return all;
  };
  await repoll(page);
  await page.waitForFunction(() => document.querySelector("#t-meta .stage").textContent === "Review", null, { timeout: 4000 }).catch(() => {});
  const got = await page.evaluate(() => [document.querySelector("#t-meta .stage").textContent, document.querySelector("#t-title").textContent]);
  check("-", "a working task moved to another stage updates stage and title", got[0] === "Review" && got[1] === "Renamed loader", got.join(" / "));
  patchList = null;
});
await inState("list", {}, async (page) => {
  await page.click('li[data-id="T-0412"] .row');
  await page.waitForSelector(".ln-q");
  await page.fill("#reply", "go on");
  await page.click("#send");
  await page.waitForSelector("#chips .next", { timeout: 4000 });
  patchList = (all) => {
    for (const t of all.tasks) if (t.id !== "T-0412") Object.assign(t, { state: "running", group: "working" });
    return all;
  };
  await repoll(page);
  const gone = await page.waitForFunction(() => !document.querySelector("#chips .next"), null, { timeout: 4000 }).then(() => true, () => false);
  check("-", "Next waiting leaves when no other task waits", gone);
  patchList = null;
});
// A mouse press on Next waiting must not move focus, as on an answer chip; the click then switches task.
await inState("list", {}, async (page) => {
  await page.click('li[data-id="T-0412"] .row');
  await page.waitForSelector(".ln-q");
  await page.fill("#reply", "go on");
  await page.click("#send");
  await page.waitForSelector("#chips .next", { timeout: 4000 });
  const prevented = await page.evaluate(() => {
    const e = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
    document.querySelector("#chips [data-next]").dispatchEvent(e);
    return e.defaultPrevented;
  });
  const before = await page.evaluate(() => document.querySelector("#t-title").textContent);
  await page.click("#chips [data-next]");
  const moved = await page.waitForFunction((b) => document.querySelector("#t-title").textContent !== b, before, { timeout: 4000 }).then(() => true, () => false);
  check("-", "a mouse press on Next waiting keeps focus and the click switches task", prevented && moved, `prevented ${prevented}, moved ${moved}`);
});
// Other tasks change but T-0412 stays as it was: Next waiting must stay while others wait, then go.
await inState("list", {}, async (page) => {
  await page.click('li[data-id="T-0412"] .row');
  await page.waitForSelector(".ln-q");
  await page.fill("#reply", "go on");
  await page.click("#send");
  await page.waitForSelector("#chips .next", { timeout: 4000 });
  await repoll(page);
  await settle(page, 600);
  const kept = await page.evaluate(() => !!document.querySelector("#chips .next"));
  const working = () => page.evaluate(() => /working/i.test(document.querySelector("#t-meta").textContent));
  check("-", "Next waiting stays on an unchanged poll with other waits present", kept && await working());
  patchList = (all) => {
    for (const t of all.tasks) if (t.id !== "T-0412") Object.assign(t, { state: "running", group: "working" });
    return all;
  };
  await repoll(page);
  const gone2 = await page.waitForFunction(() => !document.querySelector("#chips .next"), null, { timeout: 4000 }).then(() => true, () => false);
  check("-", "Next waiting goes when only the other tasks changed and T-0412 stays held", gone2 && await working());
  patchList = null;
});

/* ---------- the open task leaves the list without being finished: the phone goes back to the list ---------- */
for (const [name, patch] of [["an empty list", (all) => { all.tasks = []; return all; }],
  ["a list with other tasks", (all) => { all.tasks = all.tasks.filter((t) => t.id !== "T-0412"); return all; }]]) {
  await inState("list", {}, async (page) => {
    await page.click('li[data-id="T-0412"] .row');
    await page.waitForSelector(".ln-q");
    await page.fill("#reply", "half a draft");
    patchList = patch;
    await repoll(page);
    await page.waitForFunction(() => document.querySelector("[data-view=task]").dataset.pos !== "front", null, { timeout: 4000 }).catch(() => {});
    const seen = await page.evaluate(() => ({
      pos: document.querySelector("[data-view=task]").dataset.pos, draft: document.querySelector("#reply").value,
      readOnly: document.querySelector("#reply").readOnly, row: !!document.querySelector('li[data-id="T-0412"]'),
    }));
    check("-", `a task that is gone and not finished leaves the task page and empties the field: ${name}`,
      seen.pos !== "front" && seen.draft === "" && !seen.readOnly && !seen.row, JSON.stringify(seen));
    patchList = null;
  });
}

/* ---------- a task that ends with unseen lines does not block opening the next one ---------- */
await inState("list", {}, async (page) => {
  await page.click('li[data-id="T-0412"] .row');
  await page.waitForSelector(".ln-q");
  await settle(page, 700);
  await page.evaluate(() => { document.querySelector("#term").scrollTop = 0; });
  await settle(page, 200);
  screenTail = "  ctrl+c to quit\n";
  await repoll(page);
  await page.waitForFunction(() => document.querySelector("#pill-n").textContent === "1", null, { timeout: 4000 }).catch(() => {});
  patchList = (all) => { all.tasks = all.tasks.filter((t) => t.id !== "T-0412"); return all; };
  await repoll(page);
  await page.waitForSelector('li[data-id="T-0431"] .row');
  await page.click('li[data-id="T-0431"] .row');
  await page.setViewportSize({ width: 360, height: 640 });
  await settle(page, 400);
  const pos = await page.evaluate(() => document.querySelector("[data-view=task]").dataset.pos);
  check("-", "opening another task and resizing after the open task ended with unseen lines works", pos === "front", pos);
  patchList = null; screenTail = "";
});

/* ---------- the open task finishes: its view stays, with the word, the summary and the typed text ---------- */
for (const [state, word] of [["done", "Done"], ["cancelled", "Cancelled"]]) {
  await inState("list", {}, async (page) => {
    await page.click('li[data-id="T-0412"] .row');
    await page.waitForSelector(".ln-q");
    await page.fill("#reply", "half a draft");
    detailState = state; detailSummary = SUMMARY;
    patchList = (all) => { all.tasks = all.tasks.filter((t) => t.id !== "T-0412"); return all; };
    await repoll(page);
    await page.waitForFunction((w) => document.querySelector("#t-meta").textContent.includes(w), word, { timeout: 4000 }).catch(() => {});
    await settle(page, 400);
    const seen = await page.evaluate(() => ({
      pos: document.querySelector("[data-view=task]").dataset.pos, meta: document.querySelector("#t-meta").textContent,
      summary: document.querySelector("#t-summary").textContent, draft: document.querySelector("#reply").value,
      readOnly: document.querySelector("#reply").readOnly, off: document.querySelector("#send").disabled,
      note: document.querySelector("#note").textContent, chips: document.querySelectorAll("#chips [data-q]").length,
      lines: document.querySelectorAll("#lines .ln").length,
    }));
    check("-", `a task that is ${state} while open keeps its view with ${word}, the summary and the typed text`,
      seen.pos === "front" && seen.meta.includes(word) && seen.summary === SUMMARY && seen.draft === "half a draft"
      && seen.readOnly && seen.off && seen.chips === 0 && seen.lines > 0
      && seen.note === `This task is ${state}. Nothing can be sent.`, JSON.stringify(seen));
    await page.click("#back-task");
    await front(page, "list");
    patchList = null; detailState = null;
  });
}
patchList = null; detailState = null;

/* ---------- the shells of a finished task close before the list drops it: nothing on screen goes ---------- */
await inState("list", {}, async (page) => {
  await page.click('li[data-id="T-0412"] .row');
  await page.waitForSelector(".ln-q");
  await page.fill("#reply", "half a draft");
  detailState = "done"; detailSummary = SUMMARY; terms = () => []; // the screen read answers 404
  let release;
  const held = detailGate = { p: new Promise((ok) => { release = ok; }) };
  for (let n = 0; n < 80 && !held.hit; n++) await settle(page, 100); // until the server has a task read
  await settle(page, 3600); // one screen poll passes with no shell and no task answer
  const early = await page.evaluate(() => document.querySelectorAll("#lines .ln").length);
  release();
  await page.waitForFunction(() => document.querySelector("#t-meta").textContent.includes("Done"), null, { timeout: 4000 }).catch(() => {});
  await settle(page, 3600); // another screen poll, and a list answer that still has the task
  const seen = await page.evaluate(() => ({
    meta: document.querySelector("#t-meta").textContent, summary: document.querySelector("#t-summary").textContent,
    draft: document.querySelector("#reply").value, hold: !document.querySelector("#hold").hidden,
    pills: !document.querySelector("#tpick").hidden, lines: document.querySelectorAll("#lines .ln").length,
  }));
  check("-", "a task whose shells close before the list drops it keeps its lines, Done, the summary and the typed text",
    held.hit && early > 0 && seen.lines > 0 && seen.meta.includes("Done") && seen.summary === SUMMARY
    && seen.draft === "half a draft" && !seen.hold && !seen.pills, JSON.stringify({ early, seen }));
});
terms = null; detailState = null; detailGate = null;

/* ---------- each task keeps its unsent reply while the page lives ---------- */
const openTaskRow = async (page, id) => {
  await page.click(`li[data-id="${id}"] .row`);
  await front(page, "task");
  await settle(page, 800);
};
const backToList = async (page) => {
  await page.click("#back-task");
  await front(page, "list");
  await settle(page, 700);
};
await inState("list", {}, async (page) => {
  const val = () => page.evaluate(() => document.querySelector("#reply").value);
  await openTaskRow(page, "T-0412");
  await page.fill("#reply", "for the first");
  await backToList(page);
  await openTaskRow(page, "T-0431");
  const other = await val();
  await page.fill("#reply", "for the second");
  await backToList(page);
  await openTaskRow(page, "T-0412");
  const first = await val();
  await backToList(page);
  await openTaskRow(page, "T-0431");
  const second = await val();
  check("-", "a half-typed reply stays with its task across a tap on another task",
    other === "" && first === "for the first" && second === "for the second", JSON.stringify({ other, first, second }));
});

/* ---------- one tap sends a kept reply while nothing in the reply row has the focus ---------- */
// A real press and release at one point: page.click after a fill hides a row that moves in between.
// It gives how far the middle of Send moved during the press; its top moves with the press effect.
const tapSend = async (page) => {
  const middle = async () => { const b = await page.locator("#send").boundingBox(); return { x: b.x + b.width / 2, y: b.y + b.height / 2 }; };
  const at = await middle();
  await page.mouse.move(at.x, at.y);
  await page.mouse.down();
  await settle(page, 100);
  const during = await middle();
  await page.mouse.up();
  return Math.abs(during.y - at.y);
};
await inState("list", {}, async (page) => {
  await openTaskRow(page, "T-0412");
  await page.fill("#reply", "one tap");
  await backToList(page);
  replies.length = 0;
  await openTaskRow(page, "T-0412");
  const focused = await page.evaluate(() => !!document.activeElement.closest(".comp-row"));
  const moved = await tapSend(page);
  await page.waitForFunction(() => document.querySelector("#reply").value === "", null, { timeout: 4000 }).catch(() => {});
  check("-", "one tap on Send sends a kept reply once, and the row does not move during the press",
    !focused && moved < 1 && replies.length === 1 && replies[0].text === "one tap", JSON.stringify({ focused, moved, replies }));
});

/* ---------- a kept reply is not offered as the answer of a newer question ---------- */
await inState("list", {}, async (page) => {
  const look = () => page.evaluate(() => ({
    v: document.querySelector("#reply").value, off: document.querySelector("#send").disabled,
    hold: document.querySelector("#hold").hidden ? "" : document.querySelector("#hold-t").textContent,
  }));
  detailQuestion = "q1";
  await openTaskRow(page, "T-0412");
  await page.fill("#reply", "my answer");
  await backToList(page);
  detailQuestion = "q2";
  replies.length = 0;
  await openTaskRow(page, "T-0412");
  const held = await look();
  await page.click("#hold-go");
  await settle(page, 300);
  const used = await look();
  check("-", "a kept reply for an older question shows with Send off until the user takes it",
    held.v === "my answer" && held.off && held.hold === "The question changed." && used.v === "my answer" && !used.off
    && used.hold === "" && replies.length === 0, JSON.stringify({ held, used, replies }));
  detailQuestion = null;
});
detailQuestion = null;

/* ---------- the new-lines button stays off the question while the draft grows and shrinks ---------- */
await inState("list", {}, async (page) => {
  await page.click('li[data-id="T-0412"] .row');
  await page.waitForSelector(".ln-q");
  await settle(page, 700);
  await page.evaluate(() => { document.querySelector("#term").scrollTop = 0; });
  await settle(page, 200);
  screenTail = "  ctrl+c to quit\n";
  await repoll(page);
  await page.waitForFunction(() => document.querySelector("#pill-n").textContent === "1", null, { timeout: 4000 }).catch(() => {});
  const probe = () => page.evaluate(() => {
    const pill = document.querySelector("#pill"), b = pill.getBoundingClientRect();
    const hit = [...document.querySelectorAll(".ln-q")].some((e) => {
      const r = e.getBoundingClientRect();
      return r.bottom > b.top - 4 && r.top < b.bottom + 4;
    });
    return { on: pill.dataset.on, count: document.querySelector("#pill-n").textContent, hit: pill.dataset.on === "true" && hit };
  });
  const states = [await probe()];
  await page.fill("#reply", "one\ntwo\nthree\nfour\nfive");
  await settle(page, 300);
  states.push(await probe());
  await page.fill("#reply", "");
  await settle(page, 300);
  states.push(await probe());
  check("-", "the new-lines button never covers a question line and keeps its count while the draft resizes",
    states.every((x) => !x.hit && x.count === "1"), JSON.stringify(states));
  screenTail = "";
});

/* ---------- a list answer that arrives after a 401 does not bring the tasks back ---------- */
await inState("list", {}, async (page) => {
  await page.click('li[data-id="T-0412"] .row');
  await page.waitForSelector(".ln-q");
  // The list answer is held; the screen 401 is armed before the reads start, so it always comes first.
  let release;
  listGate = { p: new Promise((ok) => { release = ok; }) };
  screen401 = true;
  await repoll(page);
  await page.waitForFunction(() => !document.querySelector("#st-401").hidden, null, { timeout: 4000 });
  release();
  await settle(page, 800);
  const seen = await page.evaluate(() => ({
    card: !document.querySelector("#st-401").hidden, list: document.querySelector("#list-main").hidden,
  }));
  check("-", "a delayed list answer after a 401 leaves the pair-again card and no tasks", seen.card && seen.list, JSON.stringify(seen));
  listGate = null; screen401 = false;
});

/* ---------- a list request the Mac never answers times out and the next poll recovers ---------- */
await inState("list", {}, async (page) => {
  hangList = true; listHits = 0;
  await repoll(page);
  await settle(page, 500);
  hangList = false;
  await repoll(page);
  const during = listHits; // the stuck request still blocks
  await settle(page, 10500);
  await repoll(page);
  await page.waitForFunction(() => document.querySelector("#live").dataset.s === "ok", null, { timeout: 4000 }).catch(() => {});
  const seen = await page.evaluate(() => ({ s: document.querySelector("#live").dataset.s, shown: !document.querySelector("#list-main").hidden }));
  check("-", "a stalled list request times out and the page is Live again", during === 1 && listHits >= 2 && seen.s === "ok" && seen.shown,
    JSON.stringify({ during, listHits, ...seen }));
});

/* ---------- an old list and an old 401 never reach a new pairing, with no reload between ---------- */
await inState("list", {}, async (page) => {
  await page.click('li[data-id="T-0412"] .row');
  await page.waitForSelector(".ln-q");
  await page.fill("#reply", "hello");
  replyDelay = 3500; replyFail = 401;
  await page.click("#send");
  await page.click("#back-task");
  await front(page, "list");
  let release;
  listGate = { p: new Promise((ok) => { release = ok; }) };
  patchList = (all) => ({ tasks: all.tasks.slice(0, 1).map((t) => ({ ...t, title: "OLD LIST" })) });
  await repoll(page);
  await settle(page, 300);
  patchList = null;
  await page.click("#logout");
  await page.click("#sh-yes");
  await front(page, "pair");
  await page.fill("#code", CODE);
  await page.click("#pair-btn");
  await page.waitForSelector("#list-main:not([hidden]) .row-li");
  release();
  await settle(page, 4000); // the old list and the old reply 401 have answered by now
  replyDelay = 0; replyFail = null;
  const seen = await page.evaluate(() => ({
    list: !document.querySelector("#list-main").hidden, card: !document.querySelector("#st-401").hidden,
    old: document.querySelector("#list-main").textContent.includes("OLD LIST"),
    rows: document.querySelectorAll("#list-main .row-li").length,
    pair: document.querySelector("[data-view=pair]").dataset.pos,
  }));
  check("-", "an old list and an old 401 do not touch a session paired again without a reload",
    seen.list && !seen.card && !seen.old && seen.rows > 1 && seen.pair === "off", JSON.stringify(seen));
});
patchList = null; replyDelay = 0; replyFail = null; listGate = null;

/* ---------- a late logout answer cannot end a session paired again ---------- */
await inState("list", {}, async (page) => {
  let release;
  logoutGate = new Promise((ok) => { release = ok; });
  await page.click("#logout");
  await page.click("#sh-yes");
  listUnauth = true; // the Mac already dropped the device: a list poll gets 401
  await repoll(page);
  await settle(page, 400);
  await page.evaluate(() => { document.querySelector("#to-pair").click(); document.querySelector("#logout").click(); });
  await settle(page, 300);
  const held = await page.evaluate(() => ({
    pair: document.querySelector("[data-view=pair]").dataset.pos, sheet: document.querySelector("#scrim").dataset.on,
  }));
  release(); logoutGate = null; listUnauth = false;
  await front(page, "pair");
  await page.fill("#code", CODE);
  await page.click("#pair-btn");
  await page.waitForSelector("#list-main:not([hidden]) .row-li");
  await repoll(page);
  await settle(page, 600);
  const ok1 = await page.evaluate(() => !document.querySelector("#list-main").hidden && document.querySelector("#st-401").hidden);
  await page.reload();
  await page.waitForSelector("#list-main:not([hidden]) .row-li");
  check("-", "a delayed logout keeps pairing closed, and the new pairing survives a poll and a reload",
    held.pair === "off" && held.sheet !== "true" && ok1, JSON.stringify(held));
});
logoutGate = null; listUnauth = false;

/* ---------- a reopened task offers no choices from an old screen ---------- */
await inState("list", {}, async (page) => {
  const chips = () => page.evaluate(() => document.querySelectorAll("#chips .qchip").length);
  const live = () => page.evaluate(() => document.querySelector("#live-tk").dataset.s);
  await page.click('li[data-id="T-0412"] .row');
  await page.waitForSelector("#chips .qchip");
  await page.click("#back-task");
  await front(page, "list");
  screenFails = 1000;
  await page.click('li[data-id="T-0412"] .row');
  await settle(page, 600);
  const c1 = await chips();
  await repoll(page); // a good list poll must not turn the screen status back to Live
  await settle(page, 500);
  const l1 = await live(), c2 = await chips();
  screenFails = 0;
  screenText = "Done with the last step.\n\nWhich branch should I use?\n\n  1. alpha\n  2. beta\n";
  await repoll(page);
  await page.waitForFunction(() => document.querySelector("#chips .qchip b")?.nextSibling?.textContent.includes("alpha"));
  const l2 = await live();
  check("-", "a failed reopen shows no old choices and Retrying; the changed menu then shows its own",
    c1 === 0 && c2 === 0 && l1 === "retry" && l2 === "ok", JSON.stringify({ c1, c2, l1, l2 }));
  // The first good answer equals the cache: the choices return at once.
  await page.click("#back-task");
  await front(page, "list");
  screenFails = 1000;
  await page.click('li[data-id="T-0412"] .row');
  await settle(page, 400);
  const c3 = await chips();
  screenFails = 0;
  await repoll(page);
  await page.waitForSelector("#chips .qchip");
  check("-", "choices wait for a screen read even when it matches the cached screen", c3 === 0);
});
screenFails = 0; screenText = null;

/* ---------- a screen read held across Back and reopen must not confirm the new visit ---------- */
await inState("list", {}, async (page) => {
  const chips = () => page.evaluate(() => document.querySelectorAll("#chips .qchip").length);
  await page.click('li[data-id="T-0412"] .row');
  await page.waitForSelector("#chips .qchip");
  await page.click("#back-task");
  await front(page, "list");
  let release;
  screenGate = new Promise((ok) => { release = ok; });
  await page.click('li[data-id="T-0412"] .row'); // this visit's read is held with the old menu
  await settle(page, 300);
  await page.click("#back-task");
  await front(page, "list");
  screenFails = 1000; // the new visit's own reads fail
  await page.click('li[data-id="T-0412"] .row');
  await settle(page, 500);
  release(); // the old answer arrives after the reopen
  await settle(page, 800);
  const c = await chips(), l = await page.evaluate(() => document.querySelector("#live-tk").dataset.s);
  check("-", "an old screen read that returns after reopen does not enable choices", c === 0 && l === "retry",
    JSON.stringify({ c, l }));
});
screenFails = 0; screenGate = null;

/* ---------- a read held across a new wait in the same visit must not offer the old menu ---------- */
await inState("list", {}, async (page) => {
  await page.evaluate(() => Object.defineProperty(document, "hidden", { get: () => !window.__go, configurable: true }));
  const chips = () => page.evaluate(() => [...document.querySelectorAll("#chips .qchip")].map((c) => c.textContent).join("|"));
  const poll = async () => {
    const got = page.waitForResponse((r) => /\/tasks(\?|$)/.test(r.url()));
    await page.evaluate(() => { window.__go = true; document.dispatchEvent(new Event("visibilitychange")); window.__go = false; });
    await got; await settle(page, 400);
  };
  patchList = needs("-T-0412"); // Working
  await poll();
  let release;
  screenGate = new Promise((ok) => { release = ok; });
  await page.click('li[data-id="T-0412"] .row'); // the read is held and will carry the old menu
  await settle(page, 400);
  patchList = null; // Needs you again, same visit
  await poll();
  const early = await chips();
  screenText = "Done.\n\nWhich file should I use?\n\n  1. one\n  2. two\n";
  release(); // the old answer arrives after the new wait began
  await settle(page, 600);
  const late = await chips();
  await page.evaluate(() => { window.__go = true; }); // the screen poll reads for the new wait
  await page.waitForFunction(() => document.querySelector("#chips .qchip"), null, { timeout: 5000 }).catch(() => {});
  const now = await chips();
  check("-", "a read from before a new wait never offers its menu; the new wait's read does",
    early === "" && late === "" && /one/.test(now) && !/alpha/.test(now), JSON.stringify({ early, late, now }));
});
screenFails = 0; screenGate = null; screenText = null; patchList = null;

/* ---------- a chip answer is dropped when its question changes or the screen read fails ---------- */
await inState("list", {}, async (page) => {
  const val = () => page.evaluate(() => document.querySelector("#reply").value);
  const off = () => page.evaluate(() => document.querySelector("#send").disabled);
  const pick = async () => { await page.click("#chips [data-q] >> nth=1"); return val(); };
  await page.click('li[data-id="T-0412"] .row');
  await page.waitForSelector("#chips [data-q]");
  const v1 = await pick();
  await repoll(page); await settle(page, 600); // the same screen again: the choice stays
  const kept = (await val()) === v1;
  screenText = "Done.\n\nWhich branch should I use?\n\n  1. alpha\n  2. beta\n  3. gamma\n";
  await repoll(page);
  await page.waitForFunction(() => document.querySelector("#chips .qchip b")?.nextSibling?.textContent.includes("alpha"));
  const v2 = await val(), d2 = await off();
  // A draft the user typed is not a chip choice: it stays when the question changes.
  await page.fill("#reply", "my own words");
  screenText = "Done.\n\nWhich file should I use?\n\n  1. one\n  2. two\n";
  await repoll(page);
  await page.waitForFunction(() => document.querySelector("#chips .qchip b")?.nextSibling?.textContent.includes("one"));
  const draft = await val();
  await page.fill("#reply", "");
  const v3 = await pick();
  screenFails = 1000; // the next read fails: the chips go and so does the choice
  await repoll(page);
  await page.waitForFunction(() => !document.querySelector("#chips .qchip"));
  const v4 = await val(), d4 = await off();
  check("-", "a chip choice is dropped when its question changes or the read fails; an unchanged poll and a typed draft stay",
    kept && v1 !== "" && v2 === "" && d2 && draft === "my own words" && v3 !== "" && v4 === "" && d4,
    JSON.stringify({ kept, v1, v2, d2, draft, v3, v4, d4 }));
});
screenFails = 0; screenText = null;

/* ---------- a chip choice follows its question text, also across a failed send ---------- */
await inState("list", {}, async (page) => {
  const val = () => page.evaluate(() => document.querySelector("#reply").value);
  const off = () => page.evaluate(() => document.querySelector("#send").disabled);
  const ask = (q) => `Done.\n\n${q}\n\n  1. yes\n  2. no\n`;
  const shows = (q) => page.waitForFunction((x) => [...document.querySelectorAll(".ln-q")].some((e) => e.textContent.includes(x)), q);
  screenText = ask("Keep the file?");
  await page.click('li[data-id="T-0412"] .row');
  await shows("Keep the file?");
  await page.click("#chips [data-q] >> nth=0");
  screenText = ask("Delete the file?"); // same options, new question
  await repoll(page); await shows("Delete the file?");
  const same = { v: await val(), d: await off() };
  await page.click("#chips [data-q] >> nth=1");
  replyDelay = 800; replyFail = 409;
  await page.click("#send");
  screenText = "Done.\n"; // the choices go while the reply is in flight
  await repoll(page);
  await page.waitForFunction(() => !document.querySelector("#chips .qchip"));
  await page.waitForFunction(() => document.querySelector("#send").dataset.state === "idle", null, { timeout: 4000 });
  const failed = { v: await val(), d: await off() };
  await page.fill("#reply", "my own words");
  screenText = ask("Keep the file?");
  await repoll(page); await shows("Keep the file?");
  replyDelay = 0; replyFail = null;
  const draft = await val();
  check("-", "a new question with the same options drops the old answer; a failed send keeps no stale choice; a draft stays",
    same.v === "" && same.d && failed.v === "" && failed.d && draft === "my own words", JSON.stringify({ same, failed, draft }));
});
replyDelay = 0; replyFail = null; screenText = null;

/* ---------- a late failed reply never re-enables a choice from an older wait ---------- */
await inState("list", {}, async (page) => {
  const val = () => page.evaluate(() => document.querySelector("#reply").value);
  const off = () => page.evaluate(() => document.querySelector("#send").disabled);
  screenText = "Done.\n\nKeep the file?\n\n  1. yes\n  2. no\n"; // the same text on both waits
  await page.click('li[data-id="T-0412"] .row');
  await page.waitForFunction(() => document.querySelectorAll("#chips [data-q]").length === 2);
  await page.click("#chips [data-q] >> nth=1");
  const picked = await val(); // option 2 filled the field
  let release; replyGate = new Promise((ok) => { release = ok; }); replyFail = 409;
  const sending = () => page.evaluate(() => document.querySelector("#send").dataset.state !== "idle");
  await page.click("#send");
  const step = (fn, arg, what) => page.waitForFunction(fn, arg, { timeout: 4000 }).catch(() => { throw new Error("missing step: " + what); });
  const later = new Date(Date.now() + 60000).toISOString(); // still NeedsInput, but a newer wait
  patchList = (all) => { for (const t of all.tasks) if (t.id === "T-0412") Object.assign(t, { updatedAt: later, since: later }); return all; };
  await repoll(page);
  await step(() => !document.querySelector("#chips .qchip"), null, "chips gone");
  await repoll(page); // a fresh screen read shows the same menu

  await step(() => document.querySelectorAll("#chips [data-q]").length === 2, null, "menu back");
  const held = await sending(); // the 409 is still held
  release(); replyGate = null;
  await page.waitForFunction(() => document.querySelector("#send").dataset.state === "idle", null, { timeout: 6000 });
  const got = { picked, v: await val(), d: await off(), held };
  const errShown = await page.evaluate(() => document.querySelector("#composer").hasAttribute("data-err")
    && document.querySelector("#note").textContent === "No agent is running in this task");
  check("-", "a delayed failed reply on an older wait shows the error, leaves the field empty and Send disabled",
    got.picked !== "" && got.v === "" && got.d && got.held && errShown, JSON.stringify({ ...got, errShown }));
  patchList = null; replyDelay = 0; replyFail = null; screenText = null;
});

/* ---------- a chip choice is dropped when only the command in the prompt changes ---------- */
await inState("list", {}, async (page) => {
  const val = () => page.evaluate(() => document.querySelector("#reply").value);
  const off = () => page.evaluate(() => document.querySelector("#send").disabled);
  const menu = (cmd) => `Reason: needs network\n\n$ ${cmd}\n\nRun it?\n\n  1. Yes (y)\n  2. No (esc)\n`;
  const shows = (x) => page.waitForFunction((c) => document.querySelector("#term").textContent.includes(c), x);
  screenText = menu("cargo fetch");
  await page.click('li[data-id="T-0412"] .row');
  await shows("cargo fetch");
  await page.waitForSelector("#chips [data-q]");
  await page.click("#chips [data-q] >> nth=0");
  const before = await val();
  screenText = menu("rm -rf target");
  await repoll(page); await shows("rm -rf target");
  const after = { v: await val(), d: await off() };
  check("-", "a chip choice is dropped when only the command changes",
    before !== "" && after.v === "" && after.d, JSON.stringify({ before, after }));
});
screenText = null;

/* ---------- same, when the command is far above the end: 8 notes, 36 notes (line 41 from the end), 80-line screen, command on line 1 ---------- */
for (const notes of [8, 36, 75]) await inState("list", {}, async (page) => {
  const val = () => page.evaluate(() => document.querySelector("#reply").value);
  const off = () => page.evaluate(() => document.querySelector("#send").disabled);
  const why = Array.from({ length: notes }, (_, i) => `note ${i + 1}`).join("\n");
  const menu = (cmd) => `$ ${cmd}\n${why}\nDo you want to proceed?\n  1. Yes (y)\n  2. No (esc)\n  3. Other\n`;
  const shows = (x) => page.waitForFunction((c) => document.querySelector("#term").textContent.includes(c), x);
  screenText = menu("cargo fetch");
  await page.click('li[data-id="T-0412"] .row');
  await shows("cargo fetch");
  await page.waitForSelector("#chips [data-q]");
  await page.click("#chips [data-q] >> nth=0");
  const before = await val();
  await repoll(page);
  const same = await val();
  screenText = menu("rm -rf target");
  await repoll(page); await shows("rm -rf target");
  const after = { v: await val(), d: await off() };
  check("-", `a long prompt (${notes} notes) drops the choice when the command changes, and keeps it when unchanged`,
    before !== "" && same === before && after.v === "" && after.d, JSON.stringify({ before, same, after }));
});
screenText = null;

/* ---------- a file read held across Back and reopen must not replace the newer text ---------- */
await inState("list", {}, async (page) => {
  await page.click('li[data-id="T-0412"] .row');
  await page.waitForSelector(".ln-q");
  await page.click("[data-seg=files]");
  await page.waitForSelector("#files [data-file]");
  let release;
  fileText = "old version"; fileGate = new Promise((ok) => { release = ok; });
  await page.click("#files [data-file] >> nth=0"); // held with the old text
  await settle(page, 300);
  await page.click("#back-file");
  fileText = "new version";
  await page.click("#files [data-file] >> nth=0");
  await page.waitForFunction(() => document.querySelector("#doc").textContent === "new version");
  release(); // the old answer arrives after the new text is shown
  await settle(page, 600);
  const doc = await page.evaluate(() => document.querySelector("#doc").textContent);
  check("-", "an older read of the same file does not overwrite its newer text", doc === "new version", doc);
  const notice = () => page.evaluate(() => document.querySelector("#doc-cut").offsetParent !== null);
  const whole = await notice();
  await page.click("#back-file");
  fileText = "only the start"; fileCut = true;
  await page.click("#files [data-file] >> nth=0");
  await page.waitForFunction(() => document.querySelector("#doc").textContent === "only the start");
  const cutShown = await notice();
  fileCut = false;
  check("-", "a cut file shows a notice, a whole file does not (M292)", !whole && cutShown, JSON.stringify({ whole, cutShown }));
});
fileText = null; fileGate = null;

/* ---------- Files: a failed first detail request is shown and retried while the task stays open ---------- */
await inState("list", {}, async (page) => {
  detailFails = 1;
  await page.click('li[data-id="T-0412"] .row');
  await page.click("[data-seg=files]");
  await page.waitForFunction(() => /Could not load the files/.test(document.querySelector("#files").textContent));
  await page.waitForSelector("#files [data-file]", { timeout: 6000 });
  // The screen waits for the terminals of the task, so it comes with the retry.
  await page.click("[data-seg=term]");
  await page.waitForSelector(".ln-q");
  check("-", "a failed detail request shows an error; Files and the screen fill in by themselves", true);
});
detailFails = 0;

/* ---------- Files: a failed refresh on a second visit shows the error, not the old list; the retry replaces it ---------- */
await inState("list", {}, async (page) => {
  extraFile = "old-note.md";
  await page.click('li[data-id="T-0412"] .row');
  await page.click("[data-seg=files]");
  await page.waitForSelector('#files [data-file="old-note.md"]');
  await page.click("#back-task");
  await settle(page, 600);
  extraFile = "new-note.md"; detailFails = 1; // the files changed on the Mac; the next read fails once
  await page.click('li[data-id="T-0412"] .row');
  await page.click("[data-seg=files]");
  await page.waitForFunction(() => /Could not load the files/.test(document.querySelector("#files").textContent), null, { timeout: 4000 });
  const stale = await page.evaluate(() => !!document.querySelector('#files [data-file="old-note.md"]'));
  await page.waitForSelector('#files [data-file="new-note.md"]', { timeout: 6000 });
  const left = await page.evaluate(() => ({ old: !!document.querySelector('#files [data-file="old-note.md"]'),
    warn: /Could not load/.test(document.querySelector("#files").textContent) }));
  check("-", "a failed Files refresh on a second visit hides the old list; the retry replaces it and clears the warning",
    !stale && !left.old && !left.warn, JSON.stringify({ stale, left }));
});
detailFails = 0; extraFile = null;

/* ---------- Files follows the list poll (D9) and keeps the same rows when nothing changed (D10) ---------- */
await inState("list", {}, async (page) => {
  const poll = async () => { // one list poll, then time for the files read it starts
    const n = listHits;
    for (let i = 0; i < 70 && listHits === n; i++) await settle(page, 100);
    await settle(page, 600);
  };
  await page.click('li[data-id="T-0412"] .row');
  await page.click("[data-seg=files]");
  await page.waitForSelector("#files [data-file]");
  await settle(page, 600);
  await page.evaluate(() => { document.querySelector("#files [data-file]")._mark = 1; });
  await poll();
  const kept = await page.evaluate(() => document.querySelector("#files [data-file]")?._mark === 1);
  check("-", "an unchanged Files list keeps the same row elements over a list poll (D10)", kept, String(kept));
  extraFile = "mac-note.md"; // added on the Mac; task state and update time stay the same
  const t0 = Date.now();
  const shown = await page.waitForSelector('#files [data-file="mac-note.md"]', { timeout: 6000 }).then(() => true, () => false);
  check("-", "a file added on the Mac shows in the open Files tab after one list poll, no tap (D9)", shown,
    JSON.stringify({ shown, ms: Date.now() - t0 }));
});
extraFile = null;

/* ---------- a question key is structured: a pipe in an option label cannot fake another menu ---------- */
await inState("list", {}, async (page) => {
  const val = () => page.evaluate(() => document.querySelector("#reply").value);
  const off = () => page.evaluate(() => document.querySelector("#send").disabled);
  screenText = "Done.\n\nWhich branch should I use?\n\n  1. A\n  2. B\n";
  await page.click('li[data-id="T-0412"] .row');
  await page.waitForSelector("#chips [data-q]");
  await page.click("#chips [data-q] >> nth=1");
  const picked = await val();
  screenText = "Done.\n\nWhich branch should I use?\n\n  1. A|2B\n"; // same joined text as the two lines before
  await repoll(page);
  await page.waitForFunction(() => document.querySelectorAll("#chips [data-q]").length === 1);
  const seen = { picked, v: await val(), d: await off() };
  check("-", "removing the chosen option behind a pipe in the next label clears the field and Send",
    picked !== "" && seen.v === "" && seen.d, JSON.stringify(seen));
});
screenText = null;

/* ---------- Files: a detail answer held across Back and reopen must not hide the newer list ---------- */
await inState("list", {}, async (page) => {
  const NEW = "unique-after.md";
  const shown = () => page.evaluate((n) => document.querySelector("#files").textContent.includes(n), NEW);
  await page.click('li[data-id="T-0412"] .row');
  await page.click("[data-seg=files]");
  await page.waitForFunction(() => /spec\.md/.test(document.querySelector("#files").textContent));
  const absent = !(await shown());
  await page.click("#back-task");
  let release;
  const held = detailGate = { p: new Promise((ok) => { release = ok; }) };
  await page.click('li[data-id="T-0412"] .row'); // this detail answer is held with the old list
  for (let n = 0; n < 50 && !held.hit; n++) await settle(page, 100); // until the server has the request
  await page.click("#back-task");
  extraFile = NEW;
  await page.click('li[data-id="T-0412"] .row');
  await page.click("[data-seg=files]");
  await page.waitForFunction((n) => document.querySelector("#files").textContent.includes(n), NEW);
  const before = await shown();
  release(); // the old answer arrives after the new list is shown
  await settle(page, 800);
  const after = await shown();
  check("-", "an earlier detail answer does not replace the Files list of the next visit",
    absent && held.hit && before && after, JSON.stringify({ absent, hit: held.hit, before, after }));
});
detailGate = null; extraFile = null;

/* ---------- terminals: one terminal has no picker; the reply names it; an unchanged screen is not sent again ---------- */
screenReads.length = 0; replies.length = 0;
await inState("task", {}, async (page) => {
  const hidden = await page.evaluate(() => document.querySelector("#tpick").hidden);
  await page.evaluate(() => { document.querySelector(".ln")._kept = true; });
  await settle(page, 3600); // one more screen poll
  const kept = await page.evaluate(() => document.querySelector(".ln")._kept === true);
  const again = screenReads.filter((r) => r.id === "T-0412" && r.terminal === "1" && r.rev).length;
  await page.fill("#reply", "one");
  await page.click("#send");
  await page.waitForFunction(() => document.querySelector("#send").dataset.state !== "sending");
  const sent = replies.at(-1);
  check("-", "one terminal: no picker, the reply names terminal 1, a read with the shown rev keeps the lines",
    hidden && kept && again > 0 && sent && sent.text === "one" && sent.terminal === "1", JSON.stringify({ hidden, kept, again, sent }));
});

/* ---------- terminals: pick rule, pills, switch, plain shell, reply to the terminal on screen ---------- */
const pillState = (page) => page.evaluate(() => ({
  shown: !document.querySelector("#tpick").hidden,
  names: [...document.querySelectorAll(".tp")].map((b) => b.dataset.n).join(),
  labels: [...document.querySelectorAll(".tp")].map((b) => b.textContent).join("|"),
  on: [...document.querySelectorAll(".tp[aria-selected=true]")].map((b) => b.dataset.n).join(),
  meta: document.querySelector("#t-meta").textContent, note: document.querySelector("#note").textContent,
  off: document.querySelector("#reply").disabled && document.querySelector("#send").disabled,
  chips: document.querySelectorAll("#chips .qchip").length, text: document.querySelector("#lines").textContent,
  all: !document.querySelector("#tp-all").hidden,
}));
const pickTerm = async (page, n, has) => {
  await page.click(`.tp[data-n="${n}"]`);
  await page.waitForFunction((x) => document.querySelector("#lines").textContent.includes(x), has);
  await settle(page, 300);
};
for (const scheme of ["light", "dark"]) {
  terms = () => [tm("1", null), tm("2", "review", "needs-you"), tm("3", "implement", "working")];
  termScreens = { 1: "$ ls\nsrc  tests\n$ ", 2: fixtureLines("claude-menu"), 3: fixtureLines("none") };
  replies.length = 0;
  await inState("task", { scheme }, async (page) => {
    await page.screenshot({ path: path.join(OUT, `${scheme}-7-terminals.png`) });
    if (scheme === "dark") return;
    const first = await pillState(page);
    const box = await page.evaluate(() => {
      const [a, b] = [...document.querySelectorAll(".tp")].map((e) => e.getBoundingClientRect());
      const run = document.querySelector("#lines .f2");
      const rule = [...document.querySelectorAll("#lines .ln")].find((e) => e.textContent.startsWith("╭──"));
      return { h: a.height, gap: b.left - a.right, green: !!run && getComputedStyle(run).color,
        rule: !!rule && [...rule.textContent].length, rh: rule && rule.getBoundingClientRect().height,
        lh: rule && 1.3 * parseFloat(getComputedStyle(rule).fontSize) };
    });
    check("-", "three terminals: the agent that needs you opens; pills in state order, 32 px high, 6 px apart",
      first.shown && first.names === "2,3,1" && first.on === "2" && first.labels === "Review|Implement|Terminal 1"
      && /Waiting/.test(first.meta) && first.chips > 0 && !first.all && Math.abs(box.h - 32) < 1 && Math.abs(box.gap - 6) < 1,
    JSON.stringify({ first, box }));
    check("-", "styled runs: a named colour comes from the theme, a row of box characters stays text one row high",
      box.green === "rgb(54, 129, 53)" && box.rule === 64 && Math.abs(box.rh - box.lh) <= 0.5, JSON.stringify(box));
    await pickTerm(page, "1", "$ ls");
    const shell = await pillState(page);
    check("-", "a plain shell: its screen shows, the reply is off with a note, no answer chips",
      shell.on === "1" && shell.off && shell.note === "No agent runs in this terminal" && shell.chips === 0
      && /Shell/.test(shell.meta) && !shell.text.includes("Fix login"), JSON.stringify(shell));
    await pickTerm(page, "3", "cargo");
    const work = await pillState(page);
    await page.fill("#reply", "go on");
    await page.click("#send");
    await page.waitForFunction(() => document.querySelector("#send").dataset.state !== "sending");
    const sent = replies.at(-1);
    check("-", "a switch shows the other agent and the reply goes to it",
      work.on === "3" && !work.off && /Working/.test(work.meta) && /Goes to Implement/.test(work.note)
      && sent && sent.text === "go on" && sent.terminal === "3", JSON.stringify({ work, sent }));
  });
}

/* ---------- terminals: seven at 360 px, the count button and the sheet ---------- */
for (const scheme of ["light", "dark"]) {
  terms = () => [tm("1", "implement", "needs-you"), tm("2", "review", "working"), tm("3", "agent-review", "working"),
    tm("4", null), tm("5", null), tm("6", null), tm("7", null)];
  termScreens = { 7: "$ echo seven\nseven\n$ " };
  await inState("task", { scheme, width: 360, height: 800 }, async (page) => {
    const row = await page.evaluate(() => ({
      n: document.querySelector("#tp-all-n").textContent, all: !document.querySelector("#tp-all").hidden,
      more: document.querySelector("#tp-row").dataset.more, dot: !document.querySelector("#tp-all-dot").hidden,
      wide: document.querySelector("#th").scrollWidth > document.querySelector("#th").clientWidth + 1,
    }));
    await page.click("#tp-all");
    await page.waitForFunction(() => document.querySelector("#tscrim").dataset.on === "true");
    await settle(page, 500);
    await page.screenshot({ path: path.join(OUT, `${scheme}-8-terminal-sheet.png`) });
    if (scheme === "dark") return;
    const heads = await page.evaluate(() => [...document.querySelectorAll(".ts-h")].map((e) => e.textContent).join());
    await page.click('.ts-row[data-n="7"]');
    await page.waitForFunction(() => document.querySelector("#lines").textContent.includes("seven"));
    await settle(page, 300);
    const after = await page.evaluate(() => {
      const b = document.querySelector('.tp[data-n="7"]').getBoundingClientRect(), r = document.querySelector("#tp-row").getBoundingClientRect();
      return { closed: document.querySelector("#tscrim").dataset.on === "false", on: b.left >= r.left - 1 && b.right <= r.right + 1,
        sel: document.querySelector(".tp[aria-selected=true]").dataset.n, dot: !document.querySelector("#tp-all-dot").hidden };
    });
    check("-", "seven terminals at 360 px: the count button opens a sheet in state groups; a row picks its terminal",
      row.n === "7 ▾" && row.all && row.more === "true" && !row.dot && !row.wide && heads === "Needs you,Working,Idle"
      && after.closed && after.on && after.sel === "7" && after.dot, JSON.stringify({ row, heads, after }));
  });
}

/* ---------- terminals: nothing of a terminal shows before the visit has picked its terminal ---------- */
terms = () => [tm("1", "implement", "working"), tm("2", "review", "needs-you")];
termScreens = { 1: fixtureLines("claude-menu"), 2: "second terminal\n$ " }; // terminal 1 holds an old question
await inState("list", {}, async (page) => {
  let release;
  const held = detailGate = { p: new Promise((ok) => { release = ok; }) };
  screenReads.length = 0;
  await page.click('li[data-id="T-0412"] .row');
  for (let n = 0; n < 50 && !held.hit; n++) await settle(page, 100); // until the server has the request
  await settle(page, 3600); // one screen poll passes with the list of terminals still on its way
  const early = await page.evaluate(() => ({ lines: document.querySelector("#lines").textContent,
    chips: document.querySelectorAll("#chips .qchip").length, pills: !document.querySelector("#tpick").hidden }));
  const before = screenReads.length;
  release();
  await page.waitForFunction(() => document.querySelector("#lines").textContent.includes("second terminal"), null, { timeout: 4000 }).catch(() => {});
  const reads = screenReads.filter((r) => r.id === "T-0412").map((r) => r.terminal);
  const late = await page.evaluate(() => ({ on: [...document.querySelectorAll(".tp[aria-selected=true]")].map((b) => b.dataset.n).join(),
    text: document.querySelector("#lines").textContent.includes("second terminal") }));
  check("-", "the list of terminals is late: no screen read, line or chip before the pick; the first read asks for terminal 2",
    held.hit && before === 0 && early.lines === "" && early.chips === 0 && !early.pills
    && reads.length > 0 && reads.every((x) => x === "2") && late.on === "2" && late.text, JSON.stringify({ early, before, reads, late }));
});
detailGate = null;

/* ---------- terminals: the terminal closes on the Mac while a draft is typed ---------- */
terms = () => [tm("1", "implement", "working"), tm("2", "review", "needs-you")];
termScreens = { 1: fixtureLines("none"), 2: fixtureLines("claude-menu") };
replies.length = 0;
await inState("task", {}, async (page) => {
  await page.fill("#reply", "draft text");
  terms = () => [tm("1", "implement", "working")]; // terminal 2 closed: its screen read answers 404
  await page.waitForSelector("#hold:not([hidden])", { timeout: 8000 }).catch(() => {});
  await page.waitForFunction(() => document.querySelector("#lines").textContent.includes("cargo"), null, { timeout: 4000 }).catch(() => {});
  const held = await page.evaluate(() => ({
    hold: document.querySelector("#hold").hidden ? "" : document.querySelector("#hold-t").textContent + " " + document.querySelector("#hold-d").textContent,
    go: document.querySelector("#hold-go").textContent, value: document.querySelector("#reply").value,
    off: document.querySelector("#send").disabled, picker: !document.querySelector("#tpick").hidden,
    text: document.querySelector("#lines").textContent.includes("cargo"),
  }));
  const none = replies.length === 0;
  await page.click("#hold-go");
  await page.waitForFunction(() => document.querySelector("#reply").value === "", null, { timeout: 4000 }).catch(() => {});
  const sent = replies.at(-1);
  check("-", "a closed terminal keeps the draft unsent, names the new terminal, and sends only after the confirm",
    held.hold === "Review closed on the Mac. Your text is kept. This is now Implement." && held.go === "Send to Implement"
    && held.value === "draft text" && held.off && !held.picker && held.text && none
    && sent && sent.text === "draft text" && sent.terminal === "1", JSON.stringify({ held, none, sent }));
});

/* ---------- terminals: a new question of an agent on no stage holds the text typed before it ---------- */
const byHand = (group, wait = null) => ({ ...tm("2", null, group), agent: "claude", wait });
terms = () => [tm("1", "implement"), byHand("idle")];
termScreens = { 1: "first terminal\n$ ", 2: "second terminal\n$ " };
await inState("list", {}, async (page) => {
  const look = () => page.evaluate(() => ({
    v: document.querySelector("#reply").value, off: document.querySelector("#send").disabled,
    hold: document.querySelector("#hold").hidden ? "" : document.querySelector("#hold-t").textContent,
  }));
  const holds = async (text) => {
    await repoll(page);
    await page.waitForFunction((t) => !document.querySelector("#hold").hidden && document.querySelector("#hold-t").textContent === t,
      text, { timeout: 8000 }).catch(() => {});
    return look();
  };
  const isHeld = (x, text) => x.v === text && x.off && x.hold === "The question changed.";
  const emptied = () => page.waitForFunction(() => document.querySelector("#reply").value === "", null, { timeout: 4000 }).catch(() => {});
  await openTaskRow(page, "T-0412");
  await pickTerm(page, "2", "second terminal");
  await page.fill("#reply", "my old text");
  replies.length = 0;
  terms = () => [tm("1", "implement"), byHand("needs-you", 7)];
  const first = await holds("The question changed.");
  await page.click("#hold-go");
  await settle(page, 300);
  const used = await look();
  terms = () => [tm("1", "implement"), byHand("needs-you", 8)]; // answered on the Mac, then it asked again
  const again = await holds("The question changed.");
  await page.click("#hold-go");
  await settle(page, 300);
  const none = replies.length === 0;
  await tapSend(page);
  await emptied();
  const sent = [...replies];
  check("-", "an agent on no stage: each new question holds the older text; the reply names no question",
    isHeld(first, "my old text") && !used.off && used.hold === "" && isHeld(again, "my old text") && none
    && sent.length === 1 && sent[0].text === "my old text" && sent[0].terminal === "2" && !("question" in sent[0]),
    JSON.stringify({ first, used, again, none, sent }));
  await settle(page, 1200); // Send is ready again
  await page.fill("#reply", "move me");
  detailQuestion = "q1";
  // It closed; the terminal now on screen waits too. Terminal 3 stays open: with a single terminal the page
  // uses the state of the task, which is Working after the reply above, and no question would hold the text.
  terms = () => [tm("1", "implement", "needs-you"), tm("3", null)];
  const closed = await holds("Terminal 2 closed on the Mac.");
  const meta = await page.evaluate(() => document.querySelector("#t-meta").textContent);
  replies.length = 0;
  await page.click("#hold-go");
  await emptied();
  check("-", "Send to <terminal> after a close sends with one tap, also when that terminal asks",
    closed.hold === "Terminal 2 closed on the Mac." && /Waiting/.test(meta) && replies.length === 1
    && replies[0].text === "move me" && replies[0].terminal === "1", JSON.stringify({ closed, meta, replies }));
});
detailQuestion = null;

/* ---------- terminals: names and screen text of the Mac show as text; a bad colour is dropped ---------- */
terms = () => [tm("1", XSS, "idle", XSS), tm("2", null)];
termScreens = { 1: [[{ t: XSS, fg: "red;background:url(/x)" }, { t: " ok", fg: "#00ff00", bg: 300 }]] };
await withPage({}, async (page) => {
  await page.goto(base + "/");
  await page.waitForSelector("#list-main:not([hidden]) .row-li");
  await page.click('li[data-id="T-0412"] .row');
  await page.waitForFunction((x) => document.querySelector("#lines").textContent.includes(x), XSS);
  const m = await page.evaluate(() => {
    const spans = [...document.querySelectorAll("#lines span")];
    // Every run has its grid width (T-0498); the rest of the style is what the screen asked for.
    return { pill: document.querySelector(".tp").textContent, imgs: document.querySelectorAll("img").length,
      widths: spans.every((e) => /^\d+(\.\d+)?px$/.test(e.style.width)),
      styles: spans.map((e) => (e.getAttribute("style") || "").replace(/\s*width: [\d.]+px;/, "").trim()).filter(Boolean).join("|") };
  });
  check("-", "terminal names and runs are text; only a checked colour reaches the style",
    m.pill === XSS && m.imgs === 0 && dialogs === 0 && m.widths && m.styles === "color: rgb(0, 255, 0);", JSON.stringify(m));
});

/* ---------- terminals: an agent's own input area is drawn, as on the desktop (T-0498) ---------- */
const withCursor = (name) => JSON.parse(fixture(`screen-${name}.json`));
const openWith = async (page, has) => {
  await page.click('li[data-id="T-0412"] .row');
  await page.waitForFunction((x) => document.querySelector("#lines").textContent.includes(x), has);
  await settle(page, 600);
  return page.evaluate(() => ({ ln: [...document.querySelectorAll("#lines .ln")].map((e) => e.textContent),
    ask: document.querySelectorAll("#lines .ln-q").length, off: document.querySelector("#reply").disabled }));
};
for (const scheme of ["light", "dark"]) {
  terms = () => [tm("1", "implement", "working", "cursor-agent")];
  termScreens = { 1: withCursor("prompt-cursor-working") };
  await inState("list", { scheme }, async (page) => {
    const m = await openWith(page, "Thinking");
    await page.screenshot({ path: path.join(OUT, `${scheme}-9-input-band.png`) });
    check("-", `${scheme}: an agent's band input and the status rows under it show; the reply field is on`,
      m.ln.some((t) => t.includes("Add a follow-up")) && m.ln.some((t) => /Thinking/.test(t)) && !m.off, JSON.stringify(m.ln.slice(-3)));
  });
  terms = () => [tm("1", "review", "needs-you")];
  termScreens = { 1: withCursor("prompt-claude") };
  await inState("list", { scheme }, async (page) => {
    const m = await openWith(page, "Worked for");
    await page.screenshot({ path: path.join(OUT, `${scheme}-10-input-box.png`) });
    const boxAsk = await page.evaluate(() => [...document.querySelectorAll("#lines .ln-q")].some((e) => e.textContent.includes("edits on") || e.textContent.trim() === "❯"));
    check("-", `${scheme}: a question over 2 rows keeps both rows; the input box and status rows show and are no question rows`,
      m.ask >= 2 && !boxAsk && m.ln.some((t) => t.includes("edits on")) && m.ln.some((t) => t.trim() === "❯"), JSON.stringify({ ask: m.ask, boxAsk, ln: m.ln.slice(-3) }));
  });
}
terms = () => [tm("1", null)];
termScreens = { 1: withCursor("prompt-claude") };
await inState("list", {}, async (page) => {
  const m = await openWith(page, "Worked for");
  check("-", "a plain shell keeps the same input box on screen", m.ln.some((t) => t.trim() === "❯") && m.off,
    JSON.stringify(m.ln.slice(-5)));
  // An agent starts, then exits, in the open terminal: the task state and update time stay the same.
  const look = () => page.evaluate(() => ({ box: [...document.querySelectorAll("#lines .ln")].some((e) => e.textContent.trim() === "❯"),
    off: document.querySelector("#reply").disabled }));
  terms = () => [tm("1", "implement")];
  await settle(page, 6000); // one list poll
  const on = await look();
  terms = () => [tm("1", null)];
  await settle(page, 6000);
  const off = await look();
  check("-", "an agent that starts or exits in the open terminal keeps the input box on screen and switches the reply after the next list poll",
    on.box && !on.off && off.box && off.off, JSON.stringify({ on, off }));
});
terms = null; termScreens = {};

/* ---------- T-0489: a task that waits for approval: the bar, Approve and Send back ---------- */
const waitsApprove = (all) => {
  if (!approved) Object.assign(all.tasks.find((t) => t.id === "T-0454"), { state: "review", group: "needs-you", waits: "approve" });
  return all;
};
const openApproval = async (page) => {
  await page.waitForSelector('.sec-needs li[data-id="T-0454"]', { timeout: 4000 });
  await page.click('li[data-id="T-0454"] .row');
  await page.waitForSelector("#apbar:not([hidden])", { timeout: 4000 });
};
const sheetOn = (page, id, on) => page.waitForFunction(([x, v]) => document.querySelector(x).dataset.on === v, [id, String(on)],
  { timeout: 4000 }).then(() => true, () => false);
const toastSays = (page, text) => page.waitForFunction((t) => document.querySelector("#toast").dataset.on === "true"
  && document.querySelector("#toast-t").textContent === t, text, { timeout: 4000 }).then(() => true, () => false);
const resetApprove = () => { approved = false; approveDetail = APPROVE; stageFail = null; stageGate = null; stageCalls.length = 0; patchList = waitsApprove; };
resetApprove();
await inState("list", {}, async (page) => {
  const row = await page.evaluate(() => (document.querySelector('.sec-needs li[data-id="T-0454"]') || {}).textContent || "");
  await openApproval(page);
  const bar = await page.evaluate(() => ({
    text: document.querySelector("#ap-t").textContent, chips: document.querySelectorAll("#chips .qchip").length,
    h: Math.min(...[...document.querySelectorAll(".ap-btns .btn")].map((b) => b.getBoundingClientRect().height)),
    meta: document.querySelector("#t-meta").textContent, reply: !document.querySelector("#reply").hidden,
  }));
  check("-", "a task that waits for approval shows Approve in Needs you; its view shows the bar, the reply field and no answer chips",
    /Approve/.test(row) && bar.text === "Ready for approval: Implement" && bar.chips === 0 && bar.h >= 44 && /Approve/.test(bar.meta)
    && bar.reply, JSON.stringify({ row, bar }));
  let release;
  stageGate = new Promise((ok) => { release = ok; });
  await page.click("#ap-yes");
  const opened = await sheetOn(page, "#ascrim", true);
  const title = await page.evaluate(() => document.querySelector("#as-t").textContent);
  await page.evaluate(() => { const b = document.querySelector("#as-yes"); b.click(); b.click(); }); // a double tap
  await settle(page, 300);
  const spin = await page.evaluate(() => document.querySelector("#as-yes").disabled && !!document.querySelector("#as-yes .loop-spin"));
  release(); stageGate = null;
  const closed = await sheetOn(page, "#ascrim", false), said = await toastSays(page, "Approved");
  await page.waitForSelector("#chips .next", { timeout: 4000 }).catch(() => {});
  const after = await page.evaluate(() => ({ meta: document.querySelector("#t-meta").textContent,
    bar: document.querySelector("#apbar").hidden, next: !!document.querySelector("#chips .next") }));
  check("-", "Approve asks once, sends one approve for the stage while the button spins, then shows Approved, Working and Next waiting",
    opened && title === "Approve Implement?" && spin && stageCalls.length === 1 && stageCalls[0].action === "approve"
    && stageCalls[0].stage === "implement" && closed && said && /Working/.test(after.meta) && after.bar && after.next,
    JSON.stringify({ opened, title, spin, stageCalls, closed, said, after }));
});
for (const scheme of ["light", "dark"]) {
  resetApprove();
  await inState("list", { scheme }, async (page) => {
    await openApproval(page);
    await page.screenshot({ path: path.join(OUT, `${scheme}-9-approve-bar.png`) });
    await page.click("#ap-back");
    await sheetOn(page, "#bscrim", true);
    const pills = await page.evaluate(() => [...document.querySelectorAll("#bs-to [data-to]")]
      .map((b) => `${b.dataset.to}:${b.getAttribute("aria-checked")}`).join());
    await page.click('#bs-to [data-to="context"]');
    await page.fill("#bs-why", "Add a test for the retry");
    await settle(page, 400);
    await page.screenshot({ path: path.join(OUT, `${scheme}-10-send-back.png`) });
    await page.click("#bs-yes");
    const closed = await sheetOn(page, "#bscrim", false), said = await toastSays(page, "Sent back to Context");
    const sent = stageCalls[0] || {};
    check("-", `Send back picks a stage and sends one call with its reason, ${scheme}`,
      pills === "context:false,implement:true" && stageCalls.length === 1 && sent.action === "send-back" && sent.stage === "implement"
      && sent.to === "context" && sent.reason === "Add a test for the retry" && closed && said, JSON.stringify({ pills, stageCalls, closed, said }));
  });
}
resetApprove();
await inState("list", {}, async (page) => {
  await openApproval(page);
  await page.click("#ap-back");
  await sheetOn(page, "#bscrim", true);
  await page.fill("#bs-why", "x".repeat(4001));
  const seen = await page.evaluate(() => ({ len: document.querySelector("#bs-why").value.length,
    off: document.querySelector("#bs-yes").disabled, err: document.querySelector("#bs-err").textContent }));
  await page.fill("#bs-why", "x".repeat(4000));
  const fits = await page.evaluate(() => !document.querySelector("#bs-yes").disabled && document.querySelector("#bs-err").hidden);
  check("-", "a 4001-letter reason stays whole, says so and keeps Send back off (M344)",
    seen.len === 4001 && seen.off && seen.err === "The reason is too long: 4001 / 4000" && fits && !stageCalls.length,
    JSON.stringify({ seen, fits }));
});
resetApprove(); stageFail = 409;
await inState("list", {}, async (page) => {
  await openApproval(page);
  await page.click("#ap-yes");
  await sheetOn(page, "#ascrim", true);
  await page.click("#as-yes");
  const closed = await sheetOn(page, "#ascrim", false), said = await toastSays(page, "This task no longer waits for approval");
  check("-", "a 409 closes the sheet and says the task no longer waits", closed && said, JSON.stringify({ closed, said }));
});
resetApprove(); stageFail = 500;
await inState("list", {}, async (page) => {
  await openApproval(page);
  await page.click("#ap-back");
  await sheetOn(page, "#bscrim", true);
  await page.fill("#bs-why", "keep me");
  await page.click("#bs-yes");
  await page.waitForSelector("#bs-err:not([hidden])", { timeout: 4000 }).catch(() => {});
  const seen = await page.evaluate(() => ({ on: document.querySelector("#bscrim").dataset.on, err: document.querySelector("#bs-err").textContent,
    why: document.querySelector("#bs-why").value, off: document.querySelector("#bs-yes").disabled }));
  check("-", "a 500 keeps the sheet open with the daemon's message and the typed reason",
    seen.on === "true" && seen.err === "The stage could not move." && seen.why === "keep me" && !seen.off, JSON.stringify(seen));
});
resetApprove();
await inState("list", {}, async (page) => {
  await openApproval(page);
  await page.click("#ap-yes");
  await sheetOn(page, "#ascrim", true);
  approved = true; // approved on the Mac: the next poll drops the wait
  await repoll(page);
  const closed = await sheetOn(page, "#ascrim", false), said = await toastSays(page, "This task no longer waits for approval");
  const bar = await page.evaluate(() => document.querySelector("#apbar").hidden);
  check("-", "a poll that drops the wait closes an open sheet and hides the bar", closed && said && bar && !stageCalls.length,
    JSON.stringify({ closed, said, bar, calls: stageCalls.length }));
});
for (const [width, scheme, reduced] of [[360, "light", false], [360, "dark", true], [430, "light", true], [430, "dark", false]]) {
  resetApprove();
  await inState("list", { width, height: 780, scheme, reduced }, async (page) => {
    await openApproval(page);
    const bar = await page.evaluate(() => {
      const r = document.querySelector("#apbar").getBoundingClientRect();
      return { over: document.documentElement.scrollWidth - innerWidth, left: r.left, right: innerWidth - r.right };
    });
    await page.click("#ap-back");
    await sheetOn(page, "#bscrim", true);
    await settle(page, reduced ? 100 : 500);
    const sheet = await page.evaluate(() => {
      const r = document.querySelector("#bscrim .sheet").getBoundingClientRect(), f = document.querySelector("#bs-why");
      return { left: r.left, right: innerWidth - r.right, bottom: innerHeight - r.bottom, font: getComputedStyle(f).fontSize,
        pills: Math.min(...[...document.querySelectorAll("#bs-to [data-to]")].map((b) => b.getBoundingClientRect().height)) };
    });
    check("-", `the approval bar and the Send back sheet fit at ${width} px, ${scheme}${reduced ? ", reduced motion" : ""}`,
      bar.over <= 0 && bar.left >= 0 && bar.right >= 0 && sheet.left >= 0 && sheet.right >= 0 && sheet.bottom >= 0
      && sheet.font === "16px" && sheet.pills >= 44, JSON.stringify({ bar, sheet }));
  });
}
resetApprove(); approveDetail = null;
await inState("list", {}, async (page) => {
  await page.waitForSelector('.sec-needs li[data-id="T-0454"]', { timeout: 4000 });
  await page.click('li[data-id="T-0454"] .row');
  await page.waitForSelector("#reply:not([hidden])", { timeout: 4000 }).catch(() => {});
  await settle(page, 400);
  const bar = await page.evaluate(() => document.querySelector("#apbar").hidden);
  check("-", "a task that waits for approval but has no approve detail shows no bar", bar, JSON.stringify({ bar }));
});
resetApprove(); approveDetail = { ...APPROVE, backTo: [{ id: "implement", name: "Implement" }] };
await inState("list", {}, async (page) => {
  await openApproval(page);
  await page.click("#ap-back");
  await sheetOn(page, "#bscrim", true);
  const pills = await page.evaluate(() => document.querySelector("#bs-to").hidden);
  let release;
  stageGate = new Promise((ok) => { release = ok; });
  await page.evaluate(() => { const b = document.querySelector("#bs-yes"); b.click(); b.click(); }); // a double tap
  await settle(page, 300);
  release(); stageGate = null;
  const closed = await sheetOn(page, "#bscrim", false);
  const sent = stageCalls[0] || {};
  check("-", "one Back to stage hides the pills; an empty reason sends no reason key; a double tap sends one request",
    pills && stageCalls.length === 1 && sent.action === "send-back" && sent.to === "implement" && !("reason" in sent) && closed,
    JSON.stringify({ pills, stageCalls, closed }));
});
// C10: two list polls with the wait unchanged keep the open Send back sheet, its pill, its reason and the bar text.
resetApprove();
await inState("list", {}, async (page) => {
  await openApproval(page);
  await page.click("#ap-back");
  await sheetOn(page, "#bscrim", true);
  await page.click('#bs-to [data-to="context"]');
  await page.fill("#bs-why", "keep across polls");
  const look = () => page.evaluate(() => ({ on: document.querySelector("#bscrim").dataset.on,
    pill: document.querySelector('#bs-to [data-to="context"]').getAttribute("aria-checked"),
    why: document.querySelector("#bs-why").value, bar: document.querySelector("#ap-t").textContent,
    toast: document.querySelector("#toast").dataset.on, same: document.querySelector('#bs-to [data-to="context"]').__mark === 1 }));
  await page.evaluate(() => { document.querySelector('#bs-to [data-to="context"]').__mark = 1; }); // a rebuilt pill loses the mark
  const before = await look();
  await settle(page, 11000); // two list polls
  const after = await look();
  check("-", "two list polls with the wait unchanged keep the Send back sheet, its pill and reason, the bar text, and show no toast",
    after.on === "true" && after.pill === "true" && after.why === "keep across polls" && after.bar === before.bar
    && after.bar === "Ready for approval: Implement" && after.toast !== "true" && after.same && !stageCalls.length,
    JSON.stringify({ before, after }));
});
// C11: a review task whose agent sits at its input box: the box shows, the bar and reply field show, no answer chips.
for (const box of [true, false]) {
  resetApprove();
  terms = () => [tm("1", "review", "needs-you")];
  termScreens = box ? { 1: withCursor("prompt-claude") } : {};
  await inState("list", {}, async (page) => {
    await openApproval(page);
    if (box) await page.waitForFunction(() => document.querySelector("#lines").textContent.includes("Worked for"));
    await settle(page, 600);
    const m = await page.evaluate(() => ({ ln: [...document.querySelectorAll("#lines .ln")].map((e) => e.textContent),
      bar: document.querySelector("#apbar").hidden ? null : document.querySelector("#ap-t").textContent,
      chips: document.querySelectorAll("#chips .qchip").length, reply: !document.querySelector("#reply").hidden }));
    check("-", `a review task ${box ? "with" : "without"} the agent's input box shows the bar and the reply field, no chips${box ? ", the box on screen" : ""}`,
      m.bar === "Ready for approval: Implement" && m.chips === 0 && m.reply
      && m.ln.some((t) => t.includes("edits on") || t.trim() === "❯") === box, JSON.stringify({ ...m, ln: m.ln.slice(-3) }));
  });
}
terms = null; termScreens = {};
// C8: the hint shows on a chip tap and on reply focus; focus on an approval button hides it with no height change.
patchList = null;
await inState("list", {}, async (page) => {
  await page.click('li[data-id="T-0412"] .row');
  await page.waitForSelector("#chips .qchip");
  await page.click("#chips .qchip");
  const chip = await page.evaluate(() => ({ q: document.querySelector("#chips .qchip").dataset.q,
    shown: document.querySelector("#note").offsetParent !== null, note: document.querySelector("#note").textContent }));
  check("-", "a chip tap shows the hint Send answers <n>", chip.shown && chip.note === `Send answers ${chip.q}`, JSON.stringify(chip));
});
resetApprove();
await inState("list", {}, async (page) => {
  await openApproval(page);
  const seen = (sel) => page.evaluate((s) => {
    if (s) document.querySelector(s).focus(); else document.activeElement.blur();
    return { shown: document.querySelector("#note").offsetParent !== null, h: document.querySelector("#composer").getBoundingClientRect().height };
  }, sel);
  const none = await seen(null), reply = await seen("#reply"), yes = await seen("#ap-yes");
  check("-", "reply focus shows the hint; Approve focus hides it and the composer keeps its height",
    reply.shown && !yes.shown && yes.h === none.h, JSON.stringify({ none, reply, yes }));
});
// C9: a press near the top of Approve while typing must still open the sheet: the bar must not move before release.
resetApprove();
await inState("list", {}, async (page) => {
  await openApproval(page);
  await page.fill("#reply", "half a draft");
  const b = await page.locator("#ap-yes").boundingBox();
  await page.mouse.move(b.x + b.width / 2, b.y + 3);
  await page.mouse.down();
  await settle(page, 300);
  await page.mouse.up();
  const opened = await sheetOn(page, "#ascrim", true);
  check("-", "with the reply focused, a press near the top of Approve opens the Approve sheet", opened, JSON.stringify({ opened, b }));
});
patchList = null; approved = false;

/* ---------- T-0498: the phone draws the shell's own grid, row for row, in a font that fits ---------- */
// Fixtures as the daemon sends them: one entry per grid row, `w` on runs with wide characters or marks.
const pad = (t, n) => t + " ".repeat(Math.max(0, n - [...t].length));
const boxRow = (t, n) => [{ t: "│", fg: 8 }, { t: pad(t, n - 2) }, { t: "│", fg: 8 }];
const OPT3 = "  3. Retry with a backoff of 1, 2 and 4 seconds between tries, then stop, show the sign-in page again"
  + " and keep the draft of the form the user typed, so nothing they wrote is lost when the session ends";
const FOOT = "  enter send   shift+enter newline   ctrl+c quit      100% context left";
const ALT = [
  [{ t: "─".repeat(74), fg: 8 }],
  [{ t: "› ", b: true }, { t: "Ask Codex to do anything", d: true }],
  [{ t: "─".repeat(74), fg: 8 }],
  [],
  [{ t: "• ", fg: 6 }, { t: "Plan: read the loader, then fix the double read." }],
  [{ t: "  └ Read src/config/loader.rs" }],
  [{ t: "  └ Edited src/config/loader.rs (+4 -9)" }],
  [],
  [{ t: "• ", fg: 6 }, { t: "The loader now reads the file once and keeps the parsed copy." }],
  [],
  [],
  [{ t: FOOT, d: true }],
];
const GRID = {
  // An entered prompt: 3 rows with a background, the middle one with no text.
  block: { who: tm("1", "implement", "working"), has: "keep the old name", cols: 74, lines: [
    [{ t: "⏺", fg: 15 }, { t: " Reading the config files." }],
    [],
    [{ t: " > please ", bg: 237 }, { t: "rename", bg: 237, b: true }, { t: " the config -> loader and ", bg: 237 },
      { t: "keep", bg: 237, i: true }, { t: pad(" the old name", 74 - 46), bg: 237 }],
    [{ t: " ".repeat(74), bg: 237 }],
    [{ t: pad("   and update the docs", 74), bg: 237 }],
    [],
    [{ t: "⏺", fg: 15 }, { t: " Renamed the loader." }],
  ] },
  // Codex: a box of rule characters, then Vietnamese text; a decomposed letter and an emoji carry `w`.
  codex: { who: tm("1", "implement", "working", "codex"), has: "Tiếp theo", cols: 74, lines: [
    [{ t: "╭" + "─".repeat(72) + "╮", fg: 8 }],
    boxRow(" >_ OpenAI Codex (v0.50.0)", 74),
    boxRow(" model: gpt-5-codex   /model to change", 74),
    [{ t: "╰" + "─".repeat(72) + "╯", fg: 8 }],
    [],
    [{ t: "• ", fg: 6 }, { t: "Đã đọc tệp cấu hình và sửa lỗi đọc hai lần trong trình nạp." }],
    [{ t: "  └ " }, { t: "Kiểm tra: ", b: true }, { t: "Vie\u0302\u0323t", w: 4 }, { t: " nam " }, { t: "\u2705", w: 2 },
      { t: " xong" }],
    [{ t: "─".repeat(74), fg: 8 }],
    [{ t: pad("› Tiếp theo: chạy lại bộ kiểm thử và cập nhật tài liệu hướng dẫn", 74) }],
  ] },
  // A 154-column Mac pane with a question; OPT3 is wider than the grid, so the server wraps it to 2 rows.
  wide: { who: tm("1", "review", "needs-you"), has: "Which retry limit", cols: 154, lines: [
    [{ t: "─".repeat(154), fg: 8 }],
    [{ t: "●", fg: 2 }, { t: " Bash(cargo test -p shop-api-auth --locked --no-fail-fast -- --nocapture session_refresh_after_expiry)" }],
    [{ t: "  ⎿  test result: FAILED. 2 passed; 1 failed; 0 ignored; 0 measured; 41 filtered out; finished in 0.42s" }],
    [],
    [{ t: "●", fg: 2 }, { t: " Which retry limit should I use for the refresh call?" }],
    [],
    [{ t: "  1. 3 tries (current)" }],
    [{ t: "  2. 5 tries" }],
    [{ t: OPT3 }],
  ] },
  // A full-screen agent that draws its input box first, on the alternate screen and off it (Windows).
  alt: { who: tm("1", "implement", "working", "codex"), has: "context left", cols: 74, rows: 12, alt: true,
    cursor: { line: 1, shown: true }, lines: ALT },
  altOff: { who: tm("1", "implement", "working", "codex"), has: "context left", cols: 74, rows: 12, alt: false,
    cursor: { line: 1, shown: true }, lines: ALT },
};
// What the page drew: the grid font, the cell width from the gauge, the pan, and each row's box.
const gridLook = (page) => page.evaluate(() => {
  const term = document.querySelector("#term"), t = term.getBoundingClientRect();
  const rows = [...document.querySelectorAll("#lines .ln")].map((e) => {
    const b = e.getBoundingClientRect(), runs = [...e.querySelectorAll(".run")], r = runs.map((x) => x.getBoundingClientRect());
    return { text: e.textContent, q: e.classList.contains("ln-q"),
      top: b.top, bottom: b.bottom, h: b.height, left: b.left, right: b.right, sw: e.scrollWidth - e.clientWidth,
      cols: runs.reduce((n, x) => n + x._c, 0), x0: r.length ? r[0].left : 0, x1: r.length ? r.at(-1).right : 0,
      // A run reaches 1 px under the next row (term.css `.run`), so no line shows between two backgrounds.
      fill: r.every((x) => Math.abs(x.top - b.top) < 0.25 && Math.abs(x.bottom - b.bottom - 1) < 0.25),
      // Each run but the last reaches 1 px under the next run, and the next run starts at its own column.
      lap: r.every((x, i) => i === 0 || Math.abs(r[i - 1].right - x.left - 1) < 0.25),
      bg: runs.some((x) => x.style.backgroundColor !== "") };
  });
  const g = { font: parseFloat(getComputedStyle(document.querySelector("#lines")).fontSize),
    cell: 0, pan: term.scrollWidth > term.clientWidth + 1, over: term.scrollWidth - term.clientWidth,
    lig: getComputedStyle(document.querySelector("#lines")).fontVariantLigatures,
    left: term.scrollLeft, tl: t.left, tr: t.right,
    bar: document.querySelector("#panbar").hidden ? 0 : document.querySelector("#panbar").getBoundingClientRect().height, chips: document.querySelectorAll("#chips .qchip").length, rows };
  const gauge = document.querySelector("#gauge"); // drawn at its own fixed font size
  g.cell = gauge.getBoundingClientRect().width / 10 / parseFloat(getComputedStyle(gauge).fontSize) * g.font;
  term.scrollTo({ left: 200, behavior: "instant" });
  g.moved = term.scrollLeft > 0;
  term.scrollTo({ left: 0, behavior: "instant" });
  return g;
});
const near = (a, b, d) => Math.abs(a - b) <= d;
const GRID_CHECKS = {
  block: ["the runs of a background block lap over the next run and row, the block is as wide as the grid, no ligatures", (g) => {
    const b = g.rows.filter((r) => r.bg);
    return b.length === 3 && b[1].text.trim() === "" && b.every((r) => r.fill && r.lap && near(r.x1 - r.x0, 74 * g.cell, 1))
      && near(b[1].top, b[0].bottom, 0.25) && near(b[2].top, b[1].bottom, 0.25) && !g.pan && g.bar === 0
      && g.lig === "none";
  }],
  codex: ["every row is one line high and each full row ends at cols x cell", (g) => {
    const full = g.rows.filter((r) => r.cols === 74);
    return full.length === 6 && full.every((r) => near(r.x1 - r.x0, 74 * g.cell, 1))
      && g.rows.every((r) => near(r.h, 1.3 * g.font, 0.5)) && !g.pan;
  }],
  wide: ["154 columns pan at 7 px under a 3 px pan bar; the question rows are grid rows, the chips answer", (g) => {
    const q = g.rows.filter((r) => r.q);
    return g.font === 7 && g.pan && g.moved && g.left === 0 && g.bar === 3 && g.chips === 3 && q.length === 6
      && q.at(-1).text === OPT3.slice(154) && q.at(-2).text === OPT3.slice(0, 154)
      && g.rows.every((r) => near(r.h, 1.3 * g.font, 0.5));
  }],
  alt: ["a full-screen agent shows every row, its footer last", (g) => g.rows.length === ALT.length
    && g.rows.at(-1).text === FOOT && g.rows[0].text.startsWith("───") && !g.pan],
};
GRID_CHECKS.altOff = GRID_CHECKS.alt;
for (const [name, fx] of Object.entries(GRID)) {
  for (const width of [360, 412]) {
    for (const scheme of ["light", "dark"]) {
      terms = () => [fx.who];
      termScreens = { 1: fx };
      await inState("list", { scheme, width, height: 800 }, async (page) => {
        await page.click('li[data-id="T-0412"] .row');
        await page.waitForFunction((x) => document.querySelector("#lines").textContent.includes(x), fx.has, { timeout: 6000 })
          .catch(() => {}); // an empty area must fail the check below, not stop the run
        if (fx.who.group === "needs-you") await page.waitForSelector("#chips .qchip", { timeout: 4000 }).catch(() => {});
        await settle(page, 600);
        const g = await gridLook(page);
        await page.screenshot({ path: path.join(OUT, `${scheme}-grid-${name}-${width}.png`) });
        const [says, ok] = GRID_CHECKS[name];
        check("-", `${name} at ${width} px, ${scheme}: ${says}`, ok(g), JSON.stringify({ ...g, rows: g.rows.map((r) =>
          [r.text.slice(0, 12), +r.h.toFixed(2), r.cols, +(r.x1 - r.x0).toFixed(2), r.q, +r.left.toFixed(1), +r.right.toFixed(1)]) }));
      });
    }
  }
}
terms = null; termScreens = {};

/* ---------- T-0502: a browser minimum font size draws the grid bigger than asked ---------- */
// A Codex prompt block on Windows: background rows, Vietnamese text in several runs, 76 columns.
const MIN_FONT = { who: tm("1", "implement", "working", "codex"), has: "kiểm thử", cols: 76, lines: [
  [{ t: "• ", fg: 6 }, { t: "Đã đọc tệp cấu hình và sửa lỗi đọc hai lần." }],
  [],
  [{ t: "› ", bg: 236, b: true }, { t: pad("Sửa lỗi đọc hai lần trong trình nạp cấu hình", 74), bg: 236 }],
  [{ t: " ".repeat(76), bg: 236 }],
  [{ t: "  ", bg: 236 }, { t: "Kiểm tra", bg: 236, b: true }, { t: pad(": chạy lại bộ kiểm thử", 66), bg: 236 }],
  [{ t: "  run the tests ", bg: 236 }, { t: "again", bg: 236, i: true }, { t: pad(" and update the docs", 55), bg: 236 }],
  [],
  [{ t: FOOT, d: true }],
] };
// Each background row: its runs and the drawn width of the text of its plain ASCII runs.
const minFontLook = (page) => page.evaluate(() => {
  const font = parseFloat(getComputedStyle(document.querySelector("#lines")).fontSize);
  const rows = [...document.querySelectorAll("#lines .ln")].map((e) => {
    const b = e.getBoundingClientRect(), runs = [...e.querySelectorAll(".run")];
    return { text: e.textContent.slice(0, 16), top: b.top, bottom: b.bottom, h: b.height,
      bg: runs.some((x) => x.style.backgroundColor !== ""),
      runs: runs.map((x) => {
        const r = x.getBoundingClientRect(), range = document.createRange();
        range.selectNodeContents(x);
        return { top: r.top, bottom: r.bottom, w: parseFloat(getComputedStyle(x).width), c: x._c,
          ascii: /^[ -~]+$/.test(x.textContent), drawn: range.getBoundingClientRect().width };
      }) };
  });
  return { font, rows };
});
const minFontOk = (g) => {
  const b = g.rows.filter((r) => r.bg), cell = (r) => r.w / r.c;
  const ascii = b.flatMap((r) => r.runs).filter((x) => x.ascii);
  return b.length === 4 && b.every((r) => r.runs.every((x) => x.bottom >= r.bottom - 0.01))
    && b.every((r, i) => i === 0 || near(r.top, b[i - 1].bottom, 0.25))
    && ascii.length > 0 && ascii.every((x) => near(x.drawn, x.w, 0.1) && near(cell(x), cell(ascii[0]), 0.01))
    && g.rows.every((r) => near(r.h, 1.3 * g.font, 0.5)) && g.font >= 11;
};
{
  const plainBrowser = browser;
  browser = await chromium.launch({ args: ["--blink-settings=minimumFontSize=11"] });
  try {
    for (const scheme of ["light", "dark"]) {
      terms = () => [MIN_FONT.who];
      termScreens = { 1: MIN_FONT };
      await inState("list", { scheme, width: 412, height: 915 }, async (page) => {
        await page.click('li[data-id="T-0412"] .row');
        await page.waitForFunction((x) => document.querySelector("#lines").textContent.includes(x), MIN_FONT.has,
          { timeout: 6000 }).catch(() => {});
        await settle(page, 600);
        const g = await minFontLook(page);
        await page.screenshot({ path: path.join(OUT, `${scheme}-grid-min-font-412.png`) });
        check("-", `minimum font size 11 px, ${scheme}: background rows touch, runs reach the row bottom, `
          + "run width = drawn text, one line a row", minFontOk(g), JSON.stringify({ font: g.font, rows: g.rows.map((r) =>
          [r.text, +r.top.toFixed(2), +r.bottom.toFixed(2), r.runs.map((x) => [+x.bottom.toFixed(2), +x.w.toFixed(2),
            +x.drawn.toFixed(2), x.c])]) }));
      });
    }
  } finally {
    await browser.close();
    browser = plainBrowser;
  }
}
terms = null; termScreens = {};

await newTaskChecks({ inState, check, settle, OUT });
await themeChecks({ inState, check, settle, OUT, setPatch: (f) => { patchList = f; } });
await pushChecks({ inState, check, settle, OUT });
await questionChecks({ inState, check, settle, OUT, setPatch: (f) => { patchList = f; } });
await changesChecks({ inState, check, settle, OUT });
await stopChecks({ inState, check, settle, OUT, setTerminals: (f, screens) => { terms = f; termScreens = screens; } });
// T-0498: the phone never sets the shell's size, so no read of the whole run names one.
check("-", "no screen read carries cols=, rows= or fit=", screenReads.length > 0 && !sizedReads.length,
  sizedReads.slice(0, 3).join(" "));

check("-", "no script errors, CSP violations or outside requests", !problems.length, [...new Set(problems)].join(" | "));
await browser.close();
server.close();
const failed = results.filter((ok) => !ok).length;
console.log(`${results.length - failed} of ${results.length} checks passed`);
process.exit(failed ? 1 : 0);
