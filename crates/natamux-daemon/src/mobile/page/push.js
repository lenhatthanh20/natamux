"use strict";
// The alerts of this phone (Web Push): one when a task has waited a few minutes. Off until the user
// turns the switch on in the This phone sheet. The Mac sends the push and sw.js shows it.
(() => {
const SAY = {
  plain: "One alert when a task has waited 3 minutes. The push service of this browser sees when, never which task.",
  none: "This browser cannot show alerts. On an iPhone, add this page to the home screen and open it from there.",
  blocked: "Alerts of this page are blocked. Allow them in the settings of this phone.",
  down: "Can't reach your Mac, so alerts stay off. Try again.",
  failed: "The alerts could not be changed. Try again.",
};
// w is the window; the tests give their own.
const can = (w) => "serviceWorker" in w.navigator && "PushManager" in w && "Notification" in w;
async function held(w) {
  const reg = await w.navigator.serviceWorker.getRegistration();
  return reg ? reg.pushManager.getSubscription() : null;
}
// On needs both sides: the Mac drops an address that its push service no longer knows.
async function isOn(w, api) {
  if (!await held(w)) return false;
  const r = await api("/push");
  return !r.ok || !!r.j && r.j.on === true;
}
// Gives what went wrong, or null.
async function turnOn(w, api, down) {
  // Before any request: iOS asks the user only inside the tap.
  const allowed = await w.Notification.requestPermission();
  if (allowed !== "granted") return allowed === "denied" ? SAY.blocked : SAY.failed;
  const bad = (r) => (down(r) ? SAY.down : r.j && r.j.message || SAY.failed);
  const got = await api("/push");
  if (!got.ok || !got.j) return bad(got);
  const worker = w.navigator.serviceWorker, reg = await worker.register("sw.js");
  await worker.ready;
  const old = await reg.pushManager.getSubscription();
  if (old) await old.unsubscribe(); // of an earlier pairing, maybe with another Mac
  const sub = await reg.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: got.j.publicKey });
  const r = await api("/push", { endpoint: sub.endpoint });
  if (r.ok) return null;
  await sub.unsubscribe();
  return bad(r);
}
async function turnOff(w, api) {
  const sub = await held(w);
  if (sub) await sub.unsubscribe(); // from here on no alert arrives, also when the Mac is not reached
  await api("/push", { endpoint: null });
  return null;
}

function setup({ api, down }) {
  const sw = document.querySelector("#al-sw"), note = document.querySelector("#al-note");
  let busy = false;
  const show = (on, text) => { sw.setAttribute("aria-checked", String(on)); note.textContent = text; };
  async function paint() {
    if (!can(window)) { sw.disabled = true; show(false, SAY.none); return; }
    const on = await isOn(window, api).catch(() => false);
    if (!busy) show(on, Notification.permission === "denied" ? SAY.blocked : SAY.plain);
  }
  sw.addEventListener("click", async () => {
    if (busy) return;
    busy = true;
    const on = sw.getAttribute("aria-checked") !== "true";
    const bad = await (on ? turnOn(window, api, down) : turnOff(window, api)).catch(() => SAY.failed);
    busy = false;
    show(bad ? !on : on, bad || SAY.plain);
  });
  return { paint };
}

if (typeof module !== "undefined") module.exports = { SAY, can, isOn, turnOn, turnOff };
else window.NxPush = { setup };
})();
