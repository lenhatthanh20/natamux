// The changed files under the stage files of the phone's task page, checked by
// scripts/mobile-shots.mjs (CI only).
import path from "node:path";

export const CHANGE_FILES = { "/changes.js": ["changes.js", "text/javascript; charset=utf-8"] };
const NONE = { files: 0, added: 0, removed: 0, changes: [] };
// Test hooks: the answer of the next reads, its status, and the tasks that were asked for.
const hooks = { body: NONE, status: 200, asked: [] };

export function changesRoute(req, parts, { json }) {
  if (req.method !== "GET" || parts[0] !== "tasks" || parts[2] !== "changes") return false;
  hooks.asked.push(parts[1]);
  json(hooks.status, hooks.body);
  return true;
}

const change = (path, status, added, removed, originalPath = null) => ({ path, status, added, removed, originalPath });
const XSS = "<img src=x onerror=alert(1)>.md";
const LIST = { files: 503, added: 1290, removed: 214, changes: [
  change("crates/shop-export/src/orders/very_long_folder_name/csv_writer_for_large_exports.rs", "M", 1204, 180),
  change("crates/shop-export/src/orders/parts.rs", "U", 86, 0),
  change("docs/export-guide.md", "R", 0, 4, "docs/exports.md"), change("old/csv.rs", "D", 0, 30),
  change(XSS, "C", null, null)] };
const look = (page) => page.evaluate(() => ({
  sum: document.querySelector("#changes-sum").textContent, all: document.querySelector("#changes").textContent,
  rows: [...document.querySelectorAll("#changes .crow")].map((e) => [...e.children].map((c) => c.textContent).join("|")),
  says: [...document.querySelectorAll("#changes .c-st")].map((e) => e.getAttribute("aria-label")).join(),
  imgs: document.querySelectorAll("#changes img").length, kept: !!document.querySelector("#changes .crow")?._mark,
  wide: [...document.querySelectorAll(".pane-files, #changes .crow")].some((e) => e.scrollWidth > e.clientWidth + 1),
}));
const has = (page, text) => page.waitForFunction((x) => document.querySelector("#changes").textContent.includes(x), text,
  { timeout: 8000 });

export async function changesChecks({ inState, check, settle, OUT }) {
  const open = async (page) => {
    await page.click('li[data-id="T-0412"] .row');
    await page.waitForSelector(".ln-q");
    const before = hooks.asked.length;
    await page.click("[data-seg=files]");
    return before;
  };
  for (const [scheme, width] of [["light", 390], ["dark", 390], ["light", 360], ["dark", 360]]) {
    Object.assign(hooks, { body: LIST, asked: [] });
    await inState("list", { scheme, width }, async (page) => {
      const before = await open(page);
      await has(page, "parts.rs");
      await settle(page, 400);
      await page.evaluate(() => document.querySelector("#changes").scrollIntoView({ block: "center" }));
      await page.screenshot({ path: path.join(OUT, `${scheme}-${width}-changes.png`) });
      const a = await look(page);
      check("C1", `Files lists the changed files with their counts (${scheme}, ${width} px)`, before === 0
        && a.sum === "503 files+1290\u2212214" && a.rows.length === 5 && a.rows[1].endsWith("|+86")
        && a.rows[2] === "R|docs/export-guide.mdfrom docs/exports.md|\u22124" && a.rows[4] === `C|${XSS}|`
        && a.says === "Modified,New file,Renamed,Deleted,Conflict" && a.all.endsWith("498 more on the Mac")
        && a.imgs === 0 && !a.wide, JSON.stringify([before, a]));
    });
  }
  await inState("list", {}, async (page) => {
    await open(page);
    await has(page, "parts.rs");
    await page.evaluate(() => { document.querySelector("#changes .crow")._mark = true; });
    await page.waitForTimeout(5600); // a poll with the same answer
    const same = await look(page);
    hooks.body = { files: 1, added: 2, removed: 0, changes: [change("later.rs", "A", 2, 0)] };
    await has(page, "later.rs");
    const next = await look(page);
    check("C2", "the list follows the poll, and keeps its rows when nothing changed", same.kept && next.rows.length === 1
      && next.sum === "1 file+2", JSON.stringify([same.kept, next]));
    Object.assign(hooks, { status: 500, body: {} });
    await has(page, "Could not load the changed files. Retrying.");
    const failed = await look(page);
    Object.assign(hooks, { status: 409, body: { error: "conflict", message: "This branch has more than one merge base" } });
    await has(page, "more than one merge base");
    Object.assign(hooks, { status: 200, body: NONE });
    await has(page, "No changed files yet");
    check("C3", "a failed read hides the old list, a refusal shows its reason, and the next read recovers",
      failed.rows.length === 0 && failed.sum === "", JSON.stringify(failed));
  });
  Object.assign(hooks, { body: NONE, status: 200 });
}
