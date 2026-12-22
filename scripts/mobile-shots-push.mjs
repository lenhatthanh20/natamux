// The alert switch of the This phone sheet, checked by scripts/mobile-shots.mjs (CI only). No push service
// is reached: the browser's push parts are stubs, and one check starts the real service worker.
import path from "node:path";

const JS = "text/javascript; charset=utf-8";
export const PUSH_FILES = { "/push.js": ["push.js", JS], "/sw.js": ["sw.js", JS] };
// Test hooks: every body sent, whether the Mac holds an address, and the status of the next answers.
const hooks = { sent: [], on: false, status: 200 };
const REFUSED = "The network settings of the Mac do not allow alerts.";

export async function pushRoute(req, parts, { json, readBody }) {
  if (parts[0] !== "push" || parts.length !== 1) return false;
  if (req.method === "GET") { json(200, { on: hooks.on, publicKey: "BPublic" }); return true; }
  const body = JSON.parse((await readBody(req)) || "{}");
  hooks.sent.push(body.endpoint);
  if (hooks.status === 200) hooks.on = body.endpoint !== null;
  json(hooks.status, hooks.status === 200 ? { ok: true } : { error: "conflict", message: REFUSED });
  return true;
}

// Runs in the page before its scripts. `answer`: what the user taps when the phone asks.
function stub(answer) {
  let sub = null;
  const calls = window.__push = [];
  const subscribe = async (o) => {
    calls.push(`subscribe ${o.userVisibleOnly} ${o.applicationServerKey}`);
    sub = { endpoint: "https://web.push.apple.com/abc", unsubscribe: async () => { calls.push("unsubscribe"); sub = null; } };
    return sub;
  };
  const reg = { pushManager: { getSubscription: async () => sub, subscribe } };
  const worker = { ready: Promise.resolve(reg), getRegistration: async () => reg,
    register: async (file) => { calls.push(`register ${file}`); return reg; } };
  Object.defineProperty(navigator, "serviceWorker", { value: worker, configurable: true });
  window.PushManager = class {};
  window.Notification = { permission: "default", requestPermission: async () => answer };
}
const look = (page) => page.evaluate(() => {
  const sw = document.querySelector("#al-sw"), b = sw.getBoundingClientRect(), q = (s) => document.querySelector(s).getBoundingClientRect();
  return { on: sw.getAttribute("aria-checked"), off: sw.disabled, note: document.querySelector("#al-note").textContent,
    calls: window.__push || [], sheet: document.querySelector("#scrim").dataset.on, w: b.width,
    order: q("#ap-seg").bottom <= b.top && q("#al-note").bottom <= q("#sh-yes").top,
    wide: document.documentElement.scrollWidth > innerWidth };
});
const noteHas = (page, text) => page.waitForFunction((t) => document.querySelector("#al-note").textContent.includes(t), text,
  { timeout: 8000 }).then(() => true, () => false);
async function open(page, answer) {
  if (answer) { await page.addInitScript(stub, answer); await page.reload(); }
  await page.waitForSelector("#list-main:not([hidden]) .row-li");
  await page.click("#logout");
  await page.waitForFunction(() => document.querySelector("#scrim").dataset.on === "true"
    && document.querySelector("#al-note").textContent !== "");
}

export async function pushChecks({ inState, check, settle, OUT }) {
  const reset = (status = 200) => Object.assign(hooks, { sent: [], on: false, status });
  for (const [scheme, width] of [["light", 390], ["dark", 390], ["light", 360], ["dark", 360]]) {
    reset();
    await inState("list", { scheme, width }, async (page) => {
      await open(page, "granted");
      const first = await look(page);
      await page.click("#al-sw");
      await page.waitForFunction(() => document.querySelector("#al-sw").getAttribute("aria-checked") === "true");
      await settle(page, 400);
      const on = await look(page), sent = [...hooks.sent];
      await page.screenshot({ path: path.join(OUT, `${scheme}-${width}-alerts-on.png`) });
      check("AL1", `the switch is off at first; a tap subscribes and tells the Mac (${scheme}, ${width} px)`,
        first.on === "false" && first.calls.length === 0 && /3 minutes/.test(first.note) && first.order && !first.wide
          && on.calls.join() === "register sw.js,subscribe true BPublic" && sent.join() === "https://web.push.apple.com/abc"
          && on.sheet === "true" && on.w === 51, JSON.stringify({ first, on, sent }));
      await page.click("#al-sw");
      await page.waitForFunction(() => document.querySelector("#al-sw").getAttribute("aria-checked") === "false");
      const off = await look(page);
      check("AL2", "a second tap ends the subscription and tells the Mac", off.calls.at(-1) === "unsubscribe"
        && hooks.sent.length === 2 && hooks.sent[1] === null, JSON.stringify({ off, sent: hooks.sent }));
    });
  }
  reset(409);
  await inState("list", {}, async (page) => {
    await open(page, "granted");
    await page.click("#al-sw");
    const said = await noteHas(page, REFUSED), a = await look(page);
    check("AL3", "the Mac refuses: its reason shows, the switch stays off and no subscription is left", said
      && a.on === "false" && a.calls.at(-1) === "unsubscribe", JSON.stringify(a));
  });
  reset();
  await inState("list", {}, async (page) => {
    await open(page, "denied");
    await page.click("#al-sw");
    const said = await noteHas(page, "blocked"), a = await look(page);
    check("AL4", "the user does not allow alerts: nothing is asked of the Mac", said && a.on === "false"
      && a.calls.length === 0 && hooks.sent.length === 0, JSON.stringify(a));
  });
  await inState("list", {}, async (page) => {
    const state = await page.evaluate(async () => {
      await navigator.serviceWorker.register("sw.js");
      const reg = await navigator.serviceWorker.ready;
      return { file: new URL(reg.active.scriptURL).pathname, scope: new URL(reg.scope).pathname };
    }).catch((e) => ({ error: e.message }));
    check("AL5", "the real service worker starts under the page's CSP", state.file === "/sw.js" && state.scope === "/",
      JSON.stringify(state));
  });
}
