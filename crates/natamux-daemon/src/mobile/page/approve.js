"use strict";
// A task that waits at a manual gate: the approval bar over the composer, and its two sheets.
// Approve asks once more (it cannot be undone from the phone); Send back picks a stage and a reason.
(() => {
const $ = (s) => document.querySelector(s);
const { h, ic } = NxTerm, enc = encodeURIComponent;
const NO_LONGER = "This task no longer waits for approval";
const MAX_REASON = 4000;

// One sheet: open, close, and its Go button that spins while a call runs.
function sheetOf(scrim, go, no, err, label) {
  const s = { busy: false, on: () => scrim.dataset.on === "true" };
  s.open = () => { err.hidden = true; scrim.dataset.on = "true"; setTimeout(() => no.focus(), 60); };
  s.close = () => { scrim.dataset.on = "false"; };
  s.spin = (on) => {
    s.busy = on;
    go.disabled = no.disabled = on;
    go.setAttribute("aria-busy", String(on));
    go.replaceChildren(on ? ic("spin", "loop-spin") : label());
  };
  s.fail = (msg) => { err.textContent = msg; err.hidden = false; };
  no.addEventListener("click", () => { if (!s.busy) s.close(); });
  scrim.addEventListener("click", (e) => { if (e.target === scrim && !s.busy) s.close(); });
  addEventListener("keydown", (e) => { if (e.key === "Escape" && s.on() && !s.busy) s.close(); });
  return s;
}

// d.S is the page state (cur, ep, vis, shown, keys, justSent). d.done(t) repaints after a 200;
// d.reload(t) reads the task again; d.unauth() runs after a 401; d.toast is the banner.
function setup(d) {
  const { S, api, down } = d, bar = $("#apbar"), pills = $("#bs-to"), why = $("#bs-why");
  const yes = sheetOf($("#ascrim"), $("#as-yes"), $("#as-no"), $("#as-err"), () => "Approve");
  const back = sheetOf($("#bscrim"), $("#bs-yes"), $("#bs-no"), $("#bs-err"), () => "Send back");
  const reasons = new Map(); // typed Send back reasons, per task and stage, in this page's memory only
  let to = null, draftKey = null;
  const waits = (t) => !!t && t.waits === "approve" && !!t.approve;
  // A short note in the banner spot about the open task; the next poll with no arrival clears it.
  function note(text) {
    Object.assign(S, { shown: [], keys: [] });
    $("#toast-t").textContent = $("#toast-live").textContent = text;
    $("#toast-d").textContent = S.cur ? S.cur.title : "";
    $("#toast").dataset.id = S.cur ? S.cur.id : "";
    $("#toast").dataset.note = "1";
    d.toast.show("nav");
  }
  const nameOf = (t, id) => ((t.approve.backTo || []).find((x) => x.id === id) || { name: id }).name;

  // A reason over the limit keeps Send back off and says by how much.
  function limit() {
    if (back.busy) return;
    const over = NxTerm.overLimit(why.value, MAX_REASON);
    $("#bs-yes").disabled = !!over;
    if (over) back.fail(`The reason is too long: ${over}`); else $("#bs-err").hidden = true;
  }
  why.addEventListener("input", () => { reasons.set(draftKey, why.value); limit(); });

  function pick(id) {
    to = id;
    pills.querySelectorAll("[data-to]").forEach((b) => b.setAttribute("aria-checked", String(b.dataset.to === id)));
  }
  function openBack() {
    const t = S.cur, a = t.approve, list = a.backTo || [];
    // A reason typed for this wait stays; another task or stage has its own.
    draftKey = t.id + "|" + a.stage;
    why.value = reasons.get(draftKey) || "";
    pills.replaceChildren(...list.map((x) => {
      const b = h("button", "bs-pill", x.name);
      b.type = "button"; b.dataset.to = x.id; b.setAttribute("role", "radio");
      return b;
    }));
    pills.hidden = list.length <= 1;
    pick(a.to);
    back.open();
    limit();
  }
  pills.addEventListener("click", (e) => { const b = e.target.closest("[data-to]"); if (b && !back.busy) pick(b.dataset.to); });
  // Keep focus in the reply on press: moving it hides the hint, the composer shrinks and the bar moves
  // before release, so the click is lost.
  $(".ap-btns").addEventListener("mousedown", (e) => e.target.closest("button") && e.preventDefault());
  $("#ap-yes").addEventListener("click", () => {
    if (!waits(S.cur)) return;
    $("#as-t").textContent = `Approve ${S.cur.approve.name}?`;
    yes.open();
  });
  $("#ap-back").addEventListener("click", () => { if (waits(S.cur)) openBack(); });

  // One request per tap: a sheet that spins takes no other.
  async function send(sheet, body, ok) {
    const t = S.cur;
    if (sheet.busy || !waits(t)) return;
    sheet.spin(true);
    const ep = S.ep, vis = S.vis, r = await api(`/tasks/${enc(t.id)}/stage`, body);
    sheet.spin(false);
    if (ep !== S.ep) { sheet.close(); return; }
    if (r.status === 401) { sheet.close(); d.unauth(); return; }
    if (r.ok) reasons.delete(`${t.id}|${body.stage}`); // sent: not offered again, also when the user left
    if (S.cur !== t || vis !== S.vis) { sheet.close(); return; } // the user left this task meanwhile
    if (r.ok && r.j) {
      sheet.close();
      if (r.j.task) NxTerm.applyRow(t, r.j.task); // state Working at once, and Next waiting when others wait
      Object.assign(t, { approve: null }); S.justSent = true;
      d.done(t); paint(); note(ok);
      return;
    }
    if (r.status === 409) { sheet.close(); note(NO_LONGER); d.reload(t); return; }
    sheet.fail((r.j && r.j.message) || (down(r) ? "Could not reach your Mac, try again" : "That did not work, try again"));
  }
  $("#as-yes").addEventListener("click", () => {
    const a = S.cur && S.cur.approve;
    if (a) send(yes, { action: "approve", stage: a.stage }, "Approved");
  });
  $("#bs-yes").addEventListener("click", () => {
    const t = S.cur, a = t && t.approve;
    if (!a || NxTerm.overLimit(why.value, MAX_REASON)) return;
    const reason = why.value.trim(), dest = to || a.to;
    const body = { action: "send-back", stage: a.stage, to: dest };
    if (reason) body.reason = reason;
    send(back, body, `Sent back to ${nameOf(t, dest)}`);
  });

  // The open task changed: show or hide the bar. A sheet open for a wait that ended (approved on
  // the Mac) closes with the same note as a late tap.
  function paint() {
    const t = S.cur, on = waits(t);
    bar.hidden = !on;
    if (on) $("#ap-t").textContent = `Ready for approval: ${t.approve.name}`;
    const open = [yes, back].filter((s) => s.on() && !s.busy);
    if (!on && open.length) { open.forEach((s) => s.close()); if (t) note(NO_LONGER); }
  }
  // A new task on screen: no sheet of the old one stays.
  const reset = () => { [yes, back].forEach((s) => { if (!s.busy) s.close(); }); paint(); };
  return { paint, note, reset, clear() { reasons.clear(); reset(); } };
}

window.NxApprove = { setup, sheetOf };
})();
