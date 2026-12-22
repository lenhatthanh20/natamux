// Tests of push.js and sw.js, the alerts of the phone page. They run in CI only:
// node --test crates/natamux-daemon/tests/mobile-page/*.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import vm from "node:vm";
import { createRequire } from "node:module";

const { SAY, can, isOn, turnOn, turnOff } = createRequire(import.meta.url)("../../src/mobile/page/push.js");
const down = (r) => r.status === 0 || r.status >= 500;
const OK = { status: 200, ok: true, j: { on: true, publicKey: "BPublic" } };

// A window with a subscription or none; `log` gets every step in order.
function phone({ sub = false, permission = "granted" } = {}) {
  const log = [];
  let held = null;
  const make = (endpoint) => ({ endpoint, unsubscribe: async () => { log.push(`unsubscribe ${endpoint}`); held = null; } });
  if (sub) held = make("old");
  const reg = { pushManager: {
    getSubscription: async () => held,
    subscribe: async (o) => { log.push(`subscribe ${o.applicationServerKey}`); held = make("new"); return held; },
  } };
  const serviceWorker = { ready: Promise.resolve(reg), getRegistration: async () => reg,
    register: async () => { log.push("register"); return reg; } };
  const w = { navigator: { serviceWorker }, PushManager: {},
    Notification: { requestPermission: async () => { log.push("ask"); return permission; } } };
  const api = (post = OK) => async (path, body) => {
    log.push(body ? `POST ${body.endpoint}` : "GET");
    return body ? post : OK;
  };
  return { w, log, api, held: () => held };
}

test("turnOn: the phone asks first, an old subscription goes, then the Mac gets the new address", async () => {
  const p = phone({ sub: true });
  assert.equal(await turnOn(p.w, p.api(), down), null);
  assert.deepEqual(p.log, ["ask", "GET", "register", "unsubscribe old", "subscribe BPublic", "POST new"]);
});

test("turnOn: a refusal of the user or the Mac leaves no subscription", async () => {
  const no = phone({ permission: "denied" });
  assert.equal(await turnOn(no.w, no.api(), down), SAY.blocked);
  assert.deepEqual(no.log, ["ask"]);
  for (const [answer, said] of [
    [{ status: 409, ok: false, j: { message: "Not allowed." } }, "Not allowed."],
    [{ status: 0, j: null }, SAY.down],
  ]) {
    const p = phone();
    assert.equal(await turnOn(p.w, p.api(answer), down), said);
    assert.equal(p.held(), null);
  }
});

test("turnOff: ends the subscription first, so it works without the Mac", async () => {
  const p = phone({ sub: true });
  assert.equal(await turnOff(p.w, p.api({ status: 0, j: null })), null);
  assert.deepEqual(p.log, ["unsubscribe old", "POST null"]);
});

test("isOn: both the phone and the Mac hold it; no request without a subscription", async () => {
  const none = phone();
  assert.equal(await isOn(none.w, none.api()), false);
  assert.deepEqual(none.log, []);
  const { w } = phone({ sub: true });
  assert.equal(await isOn(w, async () => OK), true);
  assert.equal(await isOn(w, async () => ({ ...OK, j: { on: false } })), false);
  assert.equal(await isOn(w, async () => ({ status: 0, j: null })), true);
});

test("can: every part must be there", () => {
  const { w } = phone();
  assert.equal(can(w), true);
  assert.equal(can({ ...w, navigator: {} }), false);
  const { PushManager, ...rest } = w; // Safari outside the home screen
  assert.equal(can(rest), false);
});

function worker(open) {
  const on = {}, shown = [], opened = [];
  const self = {
    addEventListener: (name, fn) => { on[name] = fn; },
    registration: { showNotification: async (title, options) => { shown.push([title, options]); } },
    clients: { matchAll: async () => open, openWindow: async (url) => { opened.push(url); } },
  };
  const file = new URL("../../src/mobile/page/sw.js", import.meta.url);
  vm.runInNewContext(fs.readFileSync(file, "utf8"), { self });
  const fire = async (name, event) => { let wait; on[name]({ ...event, waitUntil: (p) => { wait = p; } }); await wait; };
  return { fire, shown, opened };
}

test("sw: a push always shows the same text, whatever it holds", async () => {
  const w = worker([]);
  await w.fire("push", { data: { text: () => { throw new Error("read"); } } });
  assert.equal(w.shown.length, 1);
  assert.equal(w.shown[0][0], "A task needs you");
});

test("sw: a tap goes to the open page, or opens it", async () => {
  let focused = 0, closed = 0;
  const notification = { close: () => { closed++; } };
  const there = worker([{ focus: async () => { focused++; } }]);
  await there.fire("notificationclick", { notification });
  const none = worker([]);
  await none.fire("notificationclick", { notification });
  assert.deepEqual([focused, closed, there.opened, none.opened], [1, 2, [], ["/"]]);
});
