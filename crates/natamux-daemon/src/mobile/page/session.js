"use strict";
// The session with the Mac: requests, the pairing form, and the This phone sheet (alerts, theme, sign out).
(() => {
const { later, anim } = NxMotion, { ic } = NxTerm;
const $ = (s) => document.querySelector(s);

// status 0 = the Mac cannot be reached. The device cookie is HttpOnly, so this code never sees it.
// ms: a longer wait for a request that uploads files (New task).
async function api(path, body, ms = 10000) {
  // The timeout covers the body too: a request held open by a sleeping Mac ends and frees its busy flag.
  const signal = AbortSignal.timeout(ms);
  const init = body === undefined ? { credentials: "same-origin", signal }
    : { method: "POST", credentials: "same-origin", signal, headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body) };
  let r, j = null;
  try { r = await fetch(path, init); } catch { return { status: 0, j }; }
  try { j = await r.json(); } catch { /* empty or non-JSON body */ }
  return { status: r.status, ok: r.ok, j };
}
const down = (r) => r.status === 0 || r.status >= 500;

const HINT = "10 letters and digits, no look-alikes";
const PAIR_ERR = (r) => (r.status === 429 ? "Pairing is closed for 60 s. Run natamux mobile pair for a new code."
  : r.status === 400 ? "That code is not right. Check it and try again."
    : down(r) ? "Can't reach your Mac. Check the VPN and try again." : "Pairing failed. Try again.");

// paired() runs after a good code; ended() after a confirmed sign out (or a 401 to it).
function setup({ paired, ended }) {
  const code = $("#code"), pairUi = NxMotion.slots(code, $("#otp"), $("#pair-btn"), $("#code-h"), HINT);
  let pairing = false, leaving = false; // leaving: set until the logout answer (headers included) is in
  $("#pair-form").addEventListener("submit", async (e) => {
    e.preventDefault();
    const v = code.value.trim().toUpperCase();
    if (pairing) return;
    if (v.length < 10) { pairUi.hint("Enter all 10 characters of the code", true); return; }
    pairing = true; pairUi.label(ic("spin", "loop-spin"), "Pairing");
    const r = await api("/pair", { code: v, name: $("#dev").value.trim().slice(0, 40) || "My phone" });
    if (!r.ok) { pairing = false; pairUi.label(null, "Pair"); pairUi.hint(PAIR_ERR(r), true); return; }
    pairUi.label(ic("tick"), "Paired"); anim($("#hero"), "done");
    later(() => { paired(); pairing = false; }, 500);
  });
  const shNote = $("#sh-note"), SH_NOTE = shNote.textContent;
  const sheet = NxMotion.sheet($("#scrim"), $("#sh-no"), $("#sh-yes"), async () => {
    if (leaving) return;
    leaving = true; const r = await api("/logout", {}); leaving = false;
    // Only a confirmed logout or a 401 ends the session; else the cookie may still work.
    if (r.ok || r.status === 401) { ended(); return; }
    const why = down(r) ? "The Mac cannot be reached. You are still signed in." : "Sign out failed.";
    shNote.textContent = why + " Try again."; sheet.open();
  });
  const alerts = NxPush.setup({ api, down });
  // Appearance: a radio group; a tap switches the page at once and the sheet stays open.
  const radios = [...$("#ap-seg").children];
  const mark = () => radios.forEach((b) => {
    const on = b.dataset.k === NxTheme.get();
    b.setAttribute("aria-checked", String(on));
    b.tabIndex = on ? 0 : -1;
  });
  radios.forEach((b, i) => {
    b.addEventListener("click", () => { NxTheme.set(b.dataset.k); mark(); });
    b.addEventListener("keydown", (e) => {
      const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
      if (!step) return;
      e.preventDefault();
      const to = radios[(i + step + radios.length) % radios.length];
      to.focus(); to.click();
    });
  });
  $("#logout").addEventListener("click", () => {
    if (leaving) return;
    shNote.textContent = SH_NOTE; mark(); alerts.paint(); sheet.open();
  });
  // The empty pairing form, as on a first visit.
  const reset = () => {
    pairing = false; code.value = "";
    pairUi.paint(false); pairUi.hint(HINT, false); pairUi.label(null, "Pair");
  };
  return { reset, paint: () => pairUi.paint(false), leaving: () => leaving };
}

window.NxSession = { api, down, setup };
})();
