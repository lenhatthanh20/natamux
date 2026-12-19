"use strict";
// The arrival banner: it announces tasks that start to need you, and follows the list until they stop.
(() => {
const $ = (s) => document.querySelector(s);

function setup({ S, byMap, rows, scr, go }) {
  const toast = NxMotion.toast($("#toast"), scr, () => { const id = $("#toast").dataset.id; toast.hide(); go(id); },
    $("#list-scroll"), $("#tabbar"));
  // An announced task that left the list, or no longer waits, is not announced any more.
  const bannerKey = (x) => `${x.id}|${x.title}`;
  const stillWaits = (x) => byMap.get(x.id) === x && x.state === "needs";
  // List: the end of the screen that no visible announced row touches. Task and file: under the nav row.
  const place = () => (S.depth === 0 ? toast.place(S.shown.map((x) => rows[x.id])) : "nav");
  function fill(all) {
    delete $("#toast").dataset.note;
    S.shown = all; S.keys = all.map(bannerKey);
    const t = all[0], many = all.length > 1, ids = all.map((x) => x.id).join(", ");
    const one = t.waits === "approve" ? `${t.id} waits for approval` : `${t.id} needs you`;
    $("#toast-t").textContent = many ? `${all.length} tasks need you` : one;
    $("#toast-d").textContent = many ? ids : t.title;
    $("#toast-live").textContent = many ? `${all.length} tasks need you: ${ids}` : `${one}: ${t.title}`;
    $("#toast").dataset.id = t.id;
  }
  function reconcile() {
    S.arr = S.arr.filter(stillWaits);
    if (!toast.on()) { S.shown = []; return; }
    if ($("#toast").dataset.note) return; // an approval note stays for its own 4 s
    const all = NxTerm.arrivals(S.shown.filter(stillWaits), [], S.depth > 0 ? S.cur : null);
    if (!all.length) { S.shown = []; toast.hide(); return; }
    const same = (x, i) => x === S.shown[i] && bannerKey(x) === S.keys[i]; // in-place rename: key differs
    if (all.length !== S.shown.length || !all.every(same)) fill(all);
    if (S.depth === 0) place(); // rows may have moved with no new arrival; the expiry stays
  }
  function show(arr) {
    // Only when paired and online. A banner still on screen adds its tasks, so the count stays true.
    if (!S.paired || S.list !== "ok") return;
    const shown = toast.on() ? S.shown.filter(stillWaits) : [];
    const all = NxTerm.arrivals(shown, arr.filter(stillWaits), S.depth > 0 ? S.cur : null);
    if (!all.length) return;
    fill(all);
    toast.show(place());
  }
  toast.watch(() => (S.depth === 0 ? S.shown.map((x) => rows[x.id]) : []), place);
  return { toast, reconcile, show };
}

window.NxBanner = { setup };
})();
