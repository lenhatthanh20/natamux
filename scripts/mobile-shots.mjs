// CI only (.github/workflows/mobile-page.yml): serves the phone page with fixture answers and checks it
// in Chromium. Usage: node scripts/mobile-shots.mjs <out dir>
// playwright is installed in a temp dir by the workflow (PLAYWRIGHT_DIR), never in the repo.
import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const PAGE = path.join(root, "crates/natamux-daemon/src/mobile/page");
const FIX = path.join(root, "crates/natamux-daemon/tests/fixtures/mobile");
const OUT = path.resolve(process.argv[2] || "mobile-shots");
const { chromium } = createRequire(path.join(process.env.PLAYWRIGHT_DIR || root, "x.js"))("playwright");

/* ---------- fixture server: the page files, and fixture answers for the mobile routes ---------- */
const CSP = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self'; "
  + "manifest-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";
const FILES = {
  "/": ["index.html", "text/html; charset=utf-8"], "/app.css": ["app.css", "text/css; charset=utf-8"],
  "/app.js": ["app.js", "text/javascript; charset=utf-8"], "/term.js": ["term.js", "text/javascript; charset=utf-8"],
  "/motion.js": ["motion.js", "text/javascript; charset=utf-8"],
  "/manifest.webmanifest": ["manifest.webmanifest", "application/manifest+json"],
  "/icon.png": ["icon.png", "image/png"],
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
let listGate = null, screen401 = false, hangList = false, listHits = 0;
const fixture = (name) => fs.readFileSync(path.join(FIX, name), "utf8");
// "-120s" in since and updatedAt means 120 s ago, so wait ages stay the same on every run.
const fresh = (v) => {
  if (Array.isArray(v)) return v.map(fresh);
  if (v && typeof v === "object") {
    return Object.fromEntries(Object.entries(v).map(([k, x]) => [k,
      /^(since|updatedAt)$/.test(k) && /^-\d+s$/.test(x) ? new Date(Date.now() + 1000 * parseInt(x)).toISOString() : fresh(x)]));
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
    return json(200, { ok: true }, { "Set-Cookie": "nx_dev=; Max-Age=0; Path=/" });
  }
  if (req.method === "POST" && parts[2] === "reply") {
    if (replyDelay) await new Promise((done) => setTimeout(done, replyDelay));
    if (replyFail === "net") return req.socket.destroy();
    if (replyFail) return json(replyFail, { error: { code: "conflict", message: "No agent." } });
    replies.push({ id: parts[1], ...JSON.parse(await readBody(req)) });
    return json(200, { ok: true });
  }
  const list = () => {
    const all = JSON.parse(fixture(mode === "empty" ? "tasks-empty.json" : mode === "xss" ? "tasks-xss.json" : "tasks.json"));
    return patchList ? patchList(all) : all;
  };
  if (parts[0] === "tasks" && parts.length === 1) {
    listHits++;
    if (hangList) return new Promise(() => {}); // never answers; the page must time out
    if (listGate) await listGate.p;
    return json(200, list());
  }
  const id = parts[1];
  if (parts[0] === "tasks" && parts.length === 2) {
    const own = path.join(FIX, `task-${id}.json`);
    const task = fs.existsSync(own) ? JSON.parse(fs.readFileSync(own, "utf8"))
      : { ...list().tasks.find((t) => t.id === id), files: [] };
    if (mode === "manyfiles") {
      task.files = Array.from({ length: 40 }, (_, i) => ({ name: `file-${i + 1}.md`, size: 100, modifiedAt: "2026-12-14T09:12:00Z" }));
    }
    return json(200, task);
  }
  if (parts[2] === "screen" && screen401) return json(401, { error: { code: "unauthorized", message: "Revoked." } });
  if (parts[2] === "screen") return json(200, { text: fixture(`screen-${SCREENS[id] || "none"}.txt`) + screenTail });
  if (parts[2] === "files") return json(200, JSON.parse(fixture(parts[3] === XSS ? "file-xss.json" : "file-spec.md.json")));
  return json(404, { error: { code: "not_found", message: "No such route." } });
});
await new Promise((ok) => server.listen(0, "127.0.0.1", ok));
const base = `http://127.0.0.1:${server.address().port}`;

/* ---------- browser helpers ---------- */
const browser = await chromium.launch();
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

/* ---------- the 6 states ---------- */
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
};
async function inState(name, opts, fn) {
  mode = "list";
  await withPage({ ...opts, paired: name !== "pairing" }, async (page) => {
    await STATES[name](page);
    await settle(page, opts.settle ?? 900);
    await fn(page);
  });
  mode = "list";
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

/* ---------- 17: the Layout table of the spec, within 2 px ---------- */
// [selector, x, y, w, h]; null skips a value (widths that follow the text depend on the font).
const LAYOUT = {
  pairing: [[".hero", 139, 83, 112, 112], [".pair-h", 24, 217, 342, 32], [".otp", 24, 374, 342, 52],
    ["#dev", 24, 503, 342, 50], ["#pair-btn", 24, 577, 342, 50]],
  list: [[".brand", 20, 47, 254, 44], ["#hl", 20, 97, 350, 40], [".hl-sub", 20, 143, 350, 18],
    ["#meter", 20, 177, 350, 3], [".sec-needs .sec-h", 16, 202, 358, 18],
    [".sec-needs", 16, 202, 358, 268], [".sec-needs .row", 16, 227, 358, null]],
  task: [["[data-view=task] .back", 8, 47, 77, 44], ["#t-title", 20, 95, 350, 23], ["#t-meta", 20, 124, 350, 22],
    ["[data-view=task] .seg", 20, 162, 350, 36], ["#composer", 0, 644, 390, 200], ["#chips", 10, 653, 370, 102],
    ["#chips .qchip", 10, 655, null, 44], [".ln:not(.ln-q)", 20, null, 350, null], [".ln-q", 10, null, 370, null], ["#reply", 10, 763, 322, 41], ["#send", 340, 764, 40, 40]],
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
      // A terminal line is whole lines of 18 px.
      const h = document.querySelector(".ln:not(.ln-q)").getBoundingClientRect().height;
      return Math.abs(h / 18 - Math.round(h / 18)) * 18 > 2 || h < 16 ? [`.ln h ${h} is not a multiple of 18`] : [];
    }));
    check(17, `layout ${name} (${rows.length} rows)`, !bad.length, bad.join("; "));
  });
}

// The row table is for a row with a title of two lines (height 87); the first needs-you row of the
// fixture has one line, so take the first needs-you row whose title wraps. Offsets are from the row top.
await inState("list", {}, async (page) => {
  const got = await page.evaluate(() => {
    const row = [...document.querySelectorAll(".sec-needs .row")]
      .find((r) => r.querySelector(".row-title").getBoundingClientRect().height > 30);
    if (!row) return null;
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
    near("title x", got.title.x, 32); near("title y", got.title.y, 11); near("title w", got.title.w, 267); near("title h", got.title.h, 39);
    near("wait x", got.wait.x, 309); near("wait y", got.wait.y, 11); near("wait w", got.wait.w, 51); near("wait h", got.wait.h, 20);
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
    const wide = await page.evaluate(() => [...document.querySelectorAll("#term, #lines, #chips, .ln")]
      .filter((e) => e.scrollWidth > e.clientWidth + 1).map((e) => e.id || e.textContent.slice(0, 20)));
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
  }));
  await settle(page, 300);
  check(24, "title and file name show as text, no element made", title === XSS && name === XSS && m.fname === XSS
    && m.imgs === 0 && m.scripts === 3 && m.doc.includes("<script>alert(1)</script>") && dialogs === 0,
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
const bannerShows = (page, id) => page.waitForFunction((want) => document.querySelector("#toast").dataset.id === want
  && document.querySelector("#toast-t").textContent.length > 0, id, { timeout: 4000 }).then(() => true, () => false);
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

/* ---------- the open task leaves the list: the phone leaves it and clears the reply ---------- */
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
    check("-", `a task that ends while open leaves the task page and clears the reply: ${name}`,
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

check("-", "no script errors, CSP violations or outside requests", !problems.length, [...new Set(problems)].join(" | "));
await browser.close();
server.close();
const failed = results.filter((ok) => !ok).length;
console.log(`${results.length - failed} of ${results.length} checks passed`);
process.exit(failed ? 1 : 0);
