// T-0492: the tab bar and the New task sheet of the phone page, checked by scripts/mobile-shots.mjs
// (CI only). The fixture routes live here so the main script only hands requests over.
import path from "node:path";

// Test hooks: the answer of POST /workspaces (a status; "net" is ended in the browser), every body sent, rows made.
export const nt = { post: 202, bodies: [], made: [] };
const NEW_ROW = (title) => ({ id: "T-0502", title, project: "natamux", stage: "Spec", state: "running",
  group: "working", since: "-1s", createdAt: "-1s", updatedAt: "-1s" });

// The new routes. Gives true when it answered.
export async function newTaskRoute(req, url, parts, { json, readBody, fixture }) {
  const get = req.method === "GET";
  if (get && url.pathname === "/new-task") return json(200, JSON.parse(fixture("new-task.json"))), true;
  if (get && parts[0] === "repos" && parts[2] === "settings") return json(200, JSON.parse(fixture("repo-settings.json"))), true;
  if (get && parts[0] === "repos" && parts[2] === "skills") return json(200, JSON.parse(fixture("repo-skills.json"))), true;
  if (get && url.pathname === "/git/branches") return json(200, JSON.parse(fixture("branches.json"))), true;
  if (get && url.pathname === "/git/remote-branches") return json(200, JSON.parse(fixture("remote-branches.json"))), true;
  if (req.method !== "POST" || url.pathname !== "/workspaces") return false;
  const body = JSON.parse((await readBody(req)) || "{}");
  nt.bodies.push(body);
  if (nt.post === 409) return json(409, { error: "conflict", message: "Task id T-77 is already used" }), true;
  if (nt.post !== 202) return json(nt.post, { error: "internal", message: "Failed." }), true;
  nt.made.push(NEW_ROW(body.title));
  return json(202, { task: { id: "T-0502", title: body.title } }), true;
}
// The list with the rows made by the page.
export const withMade = (all) => ({ ...all, tasks: [...all.tasks, ...nt.made] });
export const NEW_FILES = {
  "/footer.js": ["footer.js", "text/javascript; charset=utf-8"],
  "/newtask-rules.js": ["newtask-rules.js", "text/javascript; charset=utf-8"],
  "/newtask-data.js": ["newtask-data.js", "text/javascript; charset=utf-8"],
  "/newtask.js": ["newtask.js", "text/javascript; charset=utf-8"],
  "/newtask.css": ["newtask.css", "text/css; charset=utf-8"],
};

const reset = () => { nt.post = 202; nt.bodies = []; nt.made = []; };
const isOpen = (page) => page.evaluate(() => document.querySelector("#screen").dataset.nt === "open");
async function openSheet(page) {
  await page.click("#t-new");
  await page.waitForFunction(() => document.querySelector("#nt-proj").options.length > 0
    && document.querySelector("#nt-base").options.length > 2);
  await page.waitForTimeout(500);
}
const reasonOf = (page) => page.evaluate(() => document.querySelector("#nt-reason").textContent);
async function pickCtx(page, label) {
  await page.click("#nt-ctx");
  await page.locator("#nt-ctx-list button", { hasText: label }).click();
}

export async function newTaskChecks({ inState, check, settle, OUT }) {
  // 1: the bar in light and dark at three widths, no sideways scroll, the last row above the bar.
  for (const scheme of ["light", "dark"]) {
    for (const width of [320, 390, 430]) {
      reset();
      await inState("list", { scheme, width }, async (page) => {
        if (width === 390) await page.screenshot({ path: path.join(OUT, `${scheme}-list-footer.png`) });
        const m = await page.evaluate(() => {
          const sc = document.querySelector("#list-scroll"); sc.scrollTop = sc.scrollHeight;
          const rows = [...document.querySelectorAll(".row-li")], bar = document.querySelector("#tabbar").getBoundingClientRect();
          const last = rows[rows.length - 1].getBoundingClientRect();
          const tabs = [...document.querySelectorAll("#tabbar .tab, #tabbar .tab-plus")].map((b) => b.getBoundingClientRect());
          return { over: document.documentElement.scrollWidth - innerWidth, gap: bar.top - last.bottom, bar: bar.height,
            n: tabs.length, small: tabs.filter((r) => r.height < 44 || r.width < 44).length };
        });
        await settle(page, 300);
        const gap = await page.evaluate(() => document.querySelector("#tabbar").getBoundingClientRect().top
          - [...document.querySelectorAll(".row-li")].pop().getBoundingClientRect().bottom);
        check("T1", `tab bar at ${width} px, ${scheme}: five slots, no sideways scroll, last row above it`,
          m.n === 5 && m.over <= 0 && gap >= 0 && m.small === 0, JSON.stringify({ ...m, gap }));
      });
    }
  }
  // 2: Refresh and This phone moved from the top nav to the bar and still work.
  await inState("list", {}, async (page) => {
    const where = await page.evaluate(() => ({
      nav: document.querySelectorAll("#nav-list #refresh, #nav-list #logout").length,
      bar: document.querySelectorAll("#tabbar #refresh, #tabbar #logout").length }));
    await page.click("#logout");
    const sheet = await page.waitForFunction(() => document.querySelector("#scrim").dataset.on === "true").then(() => true, () => false);
    await page.click("#sh-no");
    check("T2", "Refresh and This phone sit in the bar only; This phone opens Sign out", where.nav === 0 && where.bar === 2 && sheet,
      JSON.stringify(where));
  });
  // 3: Next waiting: the badge counts needs-you rows and opens the first; none: off.
  await inState("list", {}, async (page) => {
    // tasks.json has three tasks that need you.
    const m = await page.evaluate(() => ({ badge: document.querySelector("#t-badge").textContent,
      off: document.querySelector("#t-next").disabled }));
    await page.click("#t-next");
    const opened = await page.waitForFunction(() => document.querySelector("[data-view=task]").dataset.pos === "front")
      .then(() => true, () => false);
    check("T3", "Next waiting shows the needs-you count and opens a waiting task", m.badge === "3" && !m.off && opened, JSON.stringify(m));
  });
  await inState("empty", {}, async (page) => {
    const m = await page.evaluate(() => ({ off: document.querySelector("#t-next").disabled, badge: document.querySelector("#t-badge").hidden }));
    check("T3", "with nothing waiting, Next waiting is off and has no badge", m.off && m.badge, JSON.stringify(m));
  });
  // 4: + opens the sheet with the desktop defaults; no field takes focus.
  for (const scheme of ["light", "dark"]) {
    reset();
    await inState("list", { scheme }, async (page) => {
      await openSheet(page);
      await page.screenshot({ path: path.join(OUT, `${scheme}-new-task.png`) });
      const m = await page.evaluate(() => ({
        proj: document.querySelector("#nt-proj").value, wt: document.querySelector("#nt-wt").getAttribute("aria-checked"),
        base: document.querySelector("#nt-base-v").textContent, branch: document.querySelector("#nt-branch").value,
        ph: document.querySelector("#nt-branch").placeholder, agent: document.querySelector("#nt-agent").value,
        flow: document.querySelector('#nt-flow [aria-checked="true"]').dataset.v, model: document.querySelector("#nt-model").value,
        focus: document.activeElement.tagName, over: document.querySelector("#nt-body").scrollWidth - document.querySelector("#nt-body").clientWidth,
        inputs: [...document.querySelectorAll("#nt input[type=text], #nt textarea")].filter((e) => parseFloat(getComputedStyle(e).fontSize) < 16).length,
      }));
      check("T4", `New task opens with the defaults, ${scheme}`, m.proj === "natamux" && m.wt === "true" && m.base === "main (default)"
        && m.branch === "" && m.ph === "{project}/{id}-{slug}" && m.agent === "claude-code" && m.flow === "full" && m.model === ""
        && m.focus !== "INPUT" && m.focus !== "TEXTAREA" && m.over <= 0 && m.inputs === 0, JSON.stringify(m));
    });
  }
  // 5: the reason line for each blocked case.
  reset();
  await inState("list", {}, async (page) => {
    await openSheet(page);
    const got = { empty: await reasonOf(page) };
    await page.fill("#nt-title", "x".repeat(401));
    got.long = await reasonOf(page);
    got.kept = (await page.inputValue("#nt-title")).length;
    await page.fill("#nt-title", "Phone task");
    got.ok = await reasonOf(page);
    await pickCtx(page, "A GitHub issue"); got.ref = await reasonOf(page);
    await pickCtx(page, "An agent skill"); await page.fill("#nt-ref", "K-1"); got.skill = await reasonOf(page);
    await page.selectOption("#nt-skill", "review-checklist"); await page.selectOption("#nt-agent", "");
    got.skillAgent = await reasonOf(page);
    await pickCtx(page, "My notes"); await page.click('#nt-flow [data-v="one"]'); got.one = await reasonOf(page);
    await page.click('#nt-flow [data-v="full"]'); await page.selectOption("#nt-proj", "shop-api");
    got.trust = await reasonOf(page);
    const off = await page.evaluate(() => document.querySelector("#nt-go").disabled && !document.querySelector("#nt-trust-f").hidden);
    check("T5", "Start is off with the matching reason", got.empty === "Enter a title" && got.ok === ""
      && got.long === "The title is too long: 401 / 400" && got.kept === 401
      && got.ref === "Enter the reference of the context" && got.skill === "Pick a skill"
      && got.skillAgent === "Pick an agent to run the skill" && got.one === "Choose an agent for this task flow"
      && got.trust === "Approve this project on the Mac first" && off, JSON.stringify(got));
  });
  // 6 + 7: a filled form sends the desktop body; 202 closes, toasts and lists the new row.
  for (const worktree of [true, false]) {
    reset();
    await inState("list", {}, async (page) => {
      await openSheet(page);
      await page.fill("#nt-title", "T-77: Phone task");
      await page.fill("#nt-label", "Phone"); await page.press("#nt-label", "Enter");
      await page.fill("#nt-notes", "  notes  ");
      await page.selectOption("#nt-base", "dev");
      if (!worktree) await page.click("#nt-wt");
      if (worktree) await page.screenshot({ path: path.join(OUT, "light-new-task-filled.png") });
      await page.click("#nt-go");
      await page.waitForFunction(() => document.querySelector("#screen").dataset.nt !== "open");
      const toast = await page.evaluate(() => document.querySelector("#toast-t").textContent);
      await page.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
      const listed = await page.waitForSelector('li[data-id="T-0502"]', { timeout: 6000 }).then(() => true, () => false);
      const want = worktree
        ? { title: "T-77: Phone task", repo: "natamux", base: "dev", branch: "natamux/t-77-phone-task", agent: "claude-code",
          prompt: "notes", labels: ["phone"] }
        : { title: "T-77: Phone task", repo: "natamux", agent: "claude-code", prompt: "notes", worktree: false, labels: ["phone"] };
      const sent = JSON.stringify(nt.bodies[0]) === JSON.stringify(want);
      const text = worktree ? "T-0502 is being prepared." : "T-0502 is started in the main checkout.";
      check("T6", `a filled form sends the desktop body, worktree ${worktree ? "on" : "off"}`, sent, JSON.stringify(nt.bodies));
      check("T7", `202 closes the sheet, toasts and lists the task, worktree ${worktree ? "on" : "off"}`,
        toast === text && listed && nt.bodies.length === 1, JSON.stringify({ toast, listed }));
    });
  }
  // 6b: a label typed without Enter or comma is still sent, like the desktop LabelPicker::labels.
  reset();
  await inState("list", {}, async (page) => {
    await openSheet(page);
    await page.fill("#nt-label", "  Typed   Only ");
    const dirty = await page.evaluate(() => { document.querySelector("#nt-cancel").click(); return !!document.querySelector("#nt-dis-scrim[data-on=true]"); });
    await page.click("#nt-dis-no");
    await page.fill("#nt-title", "Typed label");
    await page.click("#nt-go");
    await page.waitForFunction(() => document.querySelector("#screen").dataset.nt !== "open");
    const labels = nt.bodies[0] && nt.bodies[0].labels;
    check("T6b", "a typed label without Enter is sent and counts as a change",
      dirty && JSON.stringify(labels) === JSON.stringify(["typed only"]), JSON.stringify({ dirty, labels }));
  });
  // 8: errors keep the sheet and every field.
  for (const [fail, text] of [[409, "Task id T-77 is already used"], ["net", "Can't reach your Mac. Your task was not started."],
    [500, "Can't reach your Mac. Your task was not started."]]) {
    for (const scheme of fail === 409 ? ["light", "dark"] : ["light"]) {
      reset(); nt.post = fail;
      await inState("list", { scheme }, async (page) => {
        // A dropped socket would make Chromium send the POST again on its own, so the browser ends it here.
        if (fail === "net") {
          await page.route("**/workspaces", (r) => { nt.bodies.push(JSON.parse(r.request().postData() || "{}")); return r.abort("connectionreset"); });
        }
        await openSheet(page);
        await page.fill("#nt-title", "T-77: Phone task");
        await page.fill("#nt-notes", "keep me");
        await page.click("#nt-go");
        await page.waitForSelector("#nt-banner:not([hidden])");
        await settle(page, 400);
        if (fail === 409) await page.screenshot({ path: path.join(OUT, `${scheme}-new-task-error.png`) });
        const m = await page.evaluate(() => ({ open: document.querySelector("#screen").dataset.nt, msg: document.querySelector("#nt-banner-m").textContent,
          title: document.querySelector("#nt-title").value, notes: document.querySelector("#nt-notes").value,
          go: document.querySelector("#nt-go").disabled }));
        check("T8", `a ${fail} answer keeps the sheet and the fields, ${scheme}`, m.open === "open" && m.msg === text
          && m.title === "T-77: Phone task" && m.notes === "keep me" && !m.go && nt.bodies.length === 1, JSON.stringify(m));
      });
    }
  }
  // 9: files over a limit are refused with a reason and not sent.
  reset();
  await inState("list", {}, async (page) => {
    await openSheet(page);
    const MB = 1000000, file = (name, size) => ({ name, mimeType: "text/plain", buffer: Buffer.alloc(size, 97) });
    await page.setInputFiles("#nt-files", [file("big.bin", 21 * MB)]);
    const big = await page.evaluate(() => document.querySelector("#nt-files-list").textContent);
    // Playwright refuses one call over 50 MB, so c.bin goes in a second call.
    await page.setInputFiles("#nt-files", [file("a.bin", 19 * MB), file("b.bin", 19 * MB)]);
    await page.setInputFiles("#nt-files", [file("c.bin", 19 * MB)]);
    const total = await page.evaluate(() => document.querySelector("#nt-files-list").textContent);
    await page.click("#nt-files-list .nt-chip-x");
    await page.click("#nt-files-list .nt-chip-x");
    await page.setInputFiles("#nt-files", Array.from({ length: 21 }, (_, i) => file(`f${i}.txt`, 10)));
    const many = await page.evaluate(() => ({ t: document.querySelector("#nt-files-list").textContent,
      n: document.querySelectorAll("#nt-files-list .nt-chip").length }));
    await page.fill("#nt-title", "With files");
    await page.click("#nt-go");
    await page.waitForFunction(() => document.querySelector("#screen").dataset.nt !== "open", null, { timeout: 30000 }).catch(() => {});
    const names = (nt.bodies[0] && nt.bodies[0].attachments || []).map((a) => a.name);
    check("T9", "a file over 20 MB, a 21st file and 50 MB in all are refused and not sent",
      big.includes("big.bin is larger than 20 MB") && many.n === 20 && many.t.includes("a task takes at most 20 files")
      && total.includes("c.bin is not attached: the files of a task take at most 50 MB together")
      && !names.includes("big.bin") && names.length === 20,
      JSON.stringify({ big, many: many.n, names: names.length }));
  });
  // 10: closing asks only when something was typed.
  reset();
  await inState("list", {}, async (page) => {
    await openSheet(page);
    await page.click("#nt-cancel");
    const quiet = !(await isOpen(page)) && await page.evaluate(() => document.querySelector("#nt-dis-scrim").dataset.on !== "true");
    await openSheet(page);
    await page.fill("#nt-title", "Half");
    await page.keyboard.press("Escape");
    const asked = await page.evaluate(() => document.querySelector("#nt-dis-scrim").dataset.on === "true");
    await page.click("#nt-dis-no");
    const kept = await isOpen(page) && (await page.inputValue("#nt-title")) === "Half";
    await page.click("#nt-cancel"); await page.click("#nt-dis-yes");
    await settle(page, 300);
    const gone = !(await isOpen(page));
    check("T10", "an untouched sheet closes at once; a touched one asks Discard this task?", quiet && asked && kept && gone,
      JSON.stringify({ quiet, asked, kept, gone }));
  });
  reset();
}
