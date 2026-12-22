// The Stop button of the phone's task page and its sheet, checked by scripts/mobile-shots.mjs (CI only).
import path from "node:path";

export const STOP_FILES = { "/stop.js": ["stop.js", "text/javascript; charset=utf-8"] };
// Test hooks: every stop sent, the status of the next answers, and whether the hook of Codex came.
const hooks = { sent: [], status: 200, ended: false };

export async function stopRoute(req, parts, { json, readBody }) {
  if (req.method !== "POST" || parts[0] !== "tasks" || parts[2] !== "interrupt") return false;
  hooks.sent.push({ id: parts[1], ...JSON.parse((await readBody(req)) || "{}") });
  json(hooks.status, hooks.status === 200 ? { ok: true } : { error: "conflict", message: "Codex is not working." });
  return true;
}

const SCREEN = "\u203a Rework the settings loader\n\n\u2022 Edited src/settings/loader.rs (+42 \u22128)\n\n"
  + "\u2022 Working (1m 12s \u2022 esc to interrupt)\n";
const terminals = () => {
  const works = !hooks.ended;
  return [
    { name: "1", stage: "implement", agent: "codex", state: works ? "running" : "idle", group: works ? "working" : "idle", stop: works },
    { name: "2", stage: "review", agent: "claude", state: "running", group: "working", stop: false },
  ];
};
const look = (page) => page.evaluate(() => {
  const q = (s) => document.querySelector(s), box = (s) => { const r = q(s).getBoundingClientRect(); return [r.x, r.y, r.width, r.height]; };
  return { hidden: q("#stop").hidden, off: q("#stop").disabled, says: q("#stop").getAttribute("aria-label"), sheet: q("#xscrim").dataset.on,
    title: q("#xs-t").textContent, err: q("#xs-err").hidden ? "" : q("#xs-err").textContent, stop: box("#stop"), send: box("#send"),
    wide: document.documentElement.scrollWidth > innerWidth, meta: q("#t-meta").textContent, toast: q("#toast-t").textContent };
});
const until = (page, fn, arg, timeout = 8000) => page.waitForFunction(fn, arg, { timeout }).then(() => true, () => false);
const buttonIs = (page, state) => until(page, (s) => document.querySelector("#stop").dataset.s === s, state);
const sheetIs = (page, on) => until(page, (v) => document.querySelector("#xscrim").dataset.on === v, String(on));

export async function stopChecks({ inState, check, settle, OUT, setTerminals }) {
  const shot = (page, name) => page.screenshot({ path: path.join(OUT, `${name}.png`) });
  const open = async (page) => {
    await page.click('li[data-id="T-0454"] .row');
    await buttonIs(page, "on");
    await settle(page, 600);
  };
  setTerminals(terminals, { 1: SCREEN, 2: "claude works\n" });
  for (const [scheme, width] of [["light", 390], ["dark", 390], ["light", 360], ["dark", 360]]) {
    Object.assign(hooks, { sent: [], status: 200, ended: false });
    await inState("list", { scheme, width }, async (page) => {
      await open(page);
      const a = await look(page);
      await shot(page, `${scheme}-${width}-stop-button`);
      await page.click("#stop");
      await sheetIs(page, true);
      await settle(page, 500);
      const b = await look(page);
      await shot(page, `${scheme}-${width}-stop-sheet`);
      check("S1", `a working Codex has Stop beside Send, and a tap only asks (${scheme}, ${width} px)`, !a.hidden && !a.off
        && a.says === "Stop Codex" && a.stop[2] === 40 && a.stop[3] === 40 && Math.abs(a.stop[1] - a.send[1]) < 1
        && Math.abs(a.send[0] - a.stop[0] - 48) < 1 && !a.wide && b.title === "Stop Implement?" && hooks.sent.length === 0,
      JSON.stringify([a, b.title, hooks.sent]));
    });
  }
  await inState("list", {}, async (page) => {
    await open(page);
    await page.click("#stop");
    await sheetIs(page, true);
    await page.click("#xs-no");
    await sheetIs(page, false);
    const cancelled = hooks.sent.length === 0;
    await page.click("#stop");
    await sheetIs(page, true);
    await page.evaluate(() => { const b = document.querySelector("#xs-yes"); b.click(); b.click(); }); // a double tap
    await sheetIs(page, false);
    const busy = await buttonIs(page, "busy"), a = await look(page);
    await shot(page, "light-stop-busy");
    check("S2", "Cancel sends nothing; Stop sends one request for the terminal on screen, and the button waits", cancelled && busy
      && JSON.stringify(hooks.sent) === JSON.stringify([{ id: "T-0454", terminal: "1" }]) && a.off && a.says === "Stopping Codex",
    JSON.stringify([cancelled, hooks.sent, a]));
    hooks.ended = true;
    const gone = await buttonIs(page, "off"), b = await look(page);
    check("S3", "the hook of Codex ends the wait: the button goes and the state is Idle", gone && b.hidden && /Idle/.test(b.meta),
      JSON.stringify(b));
  });
  Object.assign(hooks, { sent: [], ended: false });
  await inState("list", {}, async (page) => {
    await open(page);
    await page.click("#stop");
    await sheetIs(page, true);
    await page.click("#xs-yes");
    await buttonIs(page, "busy");
    const back = await until(page, () => document.querySelector("#stop").dataset.s === "on", null, 18000), a = await look(page);
    check("S4", "no hook: the button comes back and a note says that Codex goes on", back && !a.off
      && a.toast.startsWith("Codex is still working."), JSON.stringify(a));
    await page.click('.tp[data-n="2"]');
    check("S5", "another agent has no Stop button", await buttonIs(page, "off"));
    await page.click('.tp[data-n="1"]');
    await buttonIs(page, "on");
    hooks.status = 500;
    await page.click("#stop");
    await sheetIs(page, true);
    await page.click("#xs-yes");
    await until(page, () => !document.querySelector("#xs-err").hidden);
    const failed = await look(page);
    hooks.status = 409;
    await page.click("#xs-yes");
    const closed = await sheetIs(page, false), late = await look(page);
    hooks.status = 200;
    check("S6", "a failed stop keeps the sheet; a late one closes it and says that nothing was sent", failed.sheet === "true"
      && failed.err === "Could not reach your Mac, try again" && closed && late.toast.endsWith("Nothing was sent."),
    JSON.stringify([failed.err, closed, late.toast]));
    await page.click("#stop");
    await sheetIs(page, true);
    hooks.ended = true;
    check("S7", "a turn that ends by itself closes the open sheet", await sheetIs(page, false));
  });
  Object.assign(hooks, { sent: [], ended: false });
  setTerminals(null, {});
}
