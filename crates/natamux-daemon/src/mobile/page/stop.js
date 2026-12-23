"use strict";
// Stop the turn of the agent on screen: the button beside Send and its sheet. The Mac sends one Esc; only the
// agent's own hook says that the turn ended, so the button spins until then.
// `look` has no DOM, so Node tests can load this file too.
(() => {
// Two list polls: an agent that still works after this did not take the Esc.
const SLOW_MS = 10000;
const OVER = "Codex is not working here now. Nothing was sent.";

// The button for terminal x of the list: "off" (nothing to stop), "on", "busy" (Esc was sent, the turn goes on)
// or "late" (still so after SLOW_MS). sent: the last stop, { tn, at }, or null.
function look(x, sent, now) {
  if (!x || !x.stop) return "off";
  if (!sent || sent.tn !== x.name) return "on";
  return now - sent.at < SLOW_MS ? "busy" : "late";
}

// d.S is the page state (cur, ep, vis). d.term(): the terminal on screen, or null. d.note(text) shows a short
// note; d.reload(t) reads the task again; d.sent() runs after the Esc went out; d.unauth() after a 401.
function setup(d) {
  const { S, api, down } = d, $ = (s) => document.querySelector(s), { ic } = NxTerm, btn = $("#stop");
  const sheet = NxApprove.sheetOf($("#xscrim"), $("#xs-yes"), $("#xs-no"), $("#xs-err"), () => "Stop");
  let sent = null, asks = null; // asks: the terminal the open sheet is about

  function paint() {
    const x = S.cur && d.term(), is = look(x, sent, Date.now());
    if (sent && (is === "late" || (is === "off" && x && x.name === sent.tn))) sent = null;
    if (is === "late") d.note("Codex is still working. Try again, or stop it on your Mac.");
    const show = is === "late" ? "on" : is;
    if (btn.dataset.s !== show) {
      btn.dataset.s = show;
      btn.hidden = show === "off";
      btn.disabled = show === "busy";
      btn.setAttribute("aria-label", show === "busy" ? "Stopping Codex" : "Stop Codex");
      btn.replaceChildren(show === "busy" ? ic("spin", "loop-spin") : ic("stop"));
    }
    // The turn ended, or another terminal came on screen, while the sheet was open.
    if (sheet.on() && !sheet.busy && (is === "off" || x.name !== asks)) { sheet.close(); if (S.cur) d.note(OVER); }
  }
  // Keep focus in the reply on press: moving it hides the hint, and the composer shrinks before release (approve.js).
  btn.addEventListener("mousedown", (e) => e.preventDefault());
  btn.addEventListener("click", () => {
    const x = S.cur && d.term();
    if (look(x, sent, Date.now()) !== "on") return;
    asks = x.name;
    $("#xs-t").textContent = `Stop ${NxPick.label(x)}?`;
    sheet.open();
  });
  $("#xs-yes").addEventListener("click", async () => {
    const t = S.cur;
    if (!t || sheet.busy) return;
    sheet.spin(true);
    const ep = S.ep, vis = S.vis, tn = asks;
    const r = await api(`/tasks/${encodeURIComponent(t.id)}/interrupt`, { terminal: tn });
    sheet.spin(false);
    if (ep !== S.ep) { sheet.close(); return; }
    if (r.status === 401) { sheet.close(); d.unauth(); return; }
    if (S.cur !== t || vis !== S.vis) { sheet.close(); return; } // the user left this task meanwhile
    if (r.ok) { sent = { tn, at: Date.now() }; sheet.close(); paint(); d.sent(); return; }
    if (r.status === 409 || r.status === 404) { sheet.close(); d.note(OVER); d.reload(t); return; }
    sheet.fail(down(r) ? "Could not reach your Mac, try again" : "That did not work, try again");
  });
  // Another task came on screen, or none: no sheet and no wait of the old one stays.
  const reset = () => { sent = null; if (!sheet.busy) sheet.close(); paint(); };
  return { paint, reset };
}

if (typeof module !== "undefined") module.exports = { look, SLOW_MS };
else window.NxStop = { setup };
})();
