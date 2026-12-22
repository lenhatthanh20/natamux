"use strict";
// The reply to the agent on screen: the field, Send and its states, the answer chips that fill the
// field, and the notes under it. A reply goes to the terminal on screen, and only to an agent.
(() => {
const $ = (s) => document.querySelector(s);
const enc = encodeURIComponent, fine = matchMedia("(pointer: fine)");
const MAX_REPLY = 4000;
const REPLY_ERR = { 409: "No agent is running in this task", 400: "The reply was not accepted" };

// The answer chips: a chip fills the field, and Send sends it.
function chipRules({ S, ta, sendB, chipsEl, comp, counter, NOTE, idle, next }) {
  const pressChips = () => chipsEl.querySelectorAll("[data-q]")
    .forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.q === ta.value)));
  // Keep focus off the chip: a focused chip shows the hint, the composer grows and moves the row before release.
  chipsEl.addEventListener("mousedown", (e) => e.target.closest("[data-q],[data-next]") && e.preventDefault());
  chipsEl.addEventListener("click", (e) => {
    const nx = e.target.closest("[data-next]"), b = e.target.closest("[data-q]");
    if (nx) { next(); return; }
    if (!b || !idle()) return;
    ta.value = b.dataset.q; S.chip = { k: chipsEl._g, v: b.dataset.q }; counter(); pressChips();
    comp.removeAttribute("data-err"); $("#note").textContent = `Send answers ${b.dataset.q}`;
    sendB.focus({ preventScroll: true }); // not the field: no keyboard over the terminal
  });
  // A chip's answer fits only the question it came from; typed drafts stay.
  function dropChip() {
    const c = S.chip;
    if (!c || c.k === chipsEl._g || !idle()) return; // a send in flight keeps it
    S.chip = null; if (ta.value === c.v) { ta.value = ""; counter(); pressChips(); $("#note").textContent = NOTE(); }
  }
  chipsEl.addEventListener("chipschange", dropChip);
  return { pressChips, dropChip };
}

// d.S is the page state (cur, chip, hold, sub, ep). d.canReply(): an agent runs in the terminal on
// screen. d.target(): the label of that terminal, or null. d.many(): the task has several terminals.
// d.sent(t, key) and d.failed(t, r) run after the answer of a reply; d.next() opens the next waiting task.
function composer(d) {
  const { S, api, down, later } = d, comp = $("#composer"), ta = $("#reply"), sendB = $("#send"), chipsEl = $("#chips");
  const idle = () => sendB.dataset.state === "idle";
  const over = () => !!NxTerm.overLimit(ta.value, MAX_REPLY);
  const off = () => ta.value.trim() === "" || over() || !d.canReply() || !!S.hold;
  // Safari has no field-sizing: grow by hand, capped at 120 px.
  function counter() {
    if (!CSS.supports("field-sizing", "content")) {
      ta.style.height = "auto"; ta.style.height = Math.min(120, ta.scrollHeight) + "px";
    }
    $("#cnt").textContent = `${[...ta.value.trim()].length} / ${MAX_REPLY}`;
    if (idle()) sendB.disabled = off();
  }
  const NOTE = () => {
    if (!d.canReply()) return "No agent runs in this terminal";
    if (over()) return "Too long to send";
    const to = d.many() && d.target();
    if (fine.matches) return (to ? `Goes to ${to} · ` : "") + "Enter sends, Shift+Enter adds a line";
    return to ? `Goes to ${to} · pasted into the terminal, then Enter` : "Pasted into the terminal, then Enter";
  };
  // A draft whose terminal closed on the Mac: kept, and not sent until the user edits it, confirms
  // the new terminal here, or picks one.
  function paintHold() {
    const hold = S.hold, to = hold && d.canReply() && d.target();
    $("#hold").hidden = !hold;
    comp.toggleAttribute("data-off", !hold && !d.canReply());
    if (!hold) return;
    $("#hold-t").textContent = `${hold.from} closed on the Mac.`;
    $("#hold-d").textContent = "Your text is kept." + (to ? ` This is now ${to}.` : "");
    $("#hold-go").hidden = !to;
    $("#hold-go").textContent = to ? `Send to ${to}` : "";
  }
  function setSend(s, msg) {
    sendB.dataset.state = s;
    comp.toggleAttribute("data-busy", s !== "idle");
    // An error stays on screen, whatever has focus, until the next edit or send.
    comp.toggleAttribute("data-err", s === "idle" && (!!msg || over()));
    ta.disabled = !d.canReply();
    sendB.disabled = s !== "idle" || off();
    $("#note").textContent = msg || (s === "sent" ? "Sent to the terminal" : s === "sending" ? "Sending" : NOTE());
    paintHold();
  }
  // A reply still on its way belongs to the old open.
  function reset() { S.sub++; S.hold = null; ta.readOnly = false; ta.value = ""; counter(); setSend("idle"); }

  const { pressChips, dropChip } = chipRules({ S, ta, sendB, chipsEl, comp, counter, NOTE, idle, next: d.next });
  ta.addEventListener("input", () => {
    if (S.chip && ta.value !== S.chip.v) S.chip = null;
    S.hold = null; // an edit confirms the terminal now on screen
    counter(); pressChips();
    if (idle()) { comp.toggleAttribute("data-err", over()); $("#note").textContent = NOTE(); }
    paintHold();
  });
  // On touch, Return adds a line and only the Send button sends.
  ta.addEventListener("keydown", (e) => {
    if (e.key !== "Enter" || e.shiftKey || e.isComposing || !fine.matches) return;
    e.preventDefault(); comp.requestSubmit();
  });
  $("#hold-go").addEventListener("click", () => { S.hold = null; setSend("idle"); comp.requestSubmit(); });
  comp.addEventListener("submit", async (e) => {
    e.preventDefault(); dropChip();
    const txt = ta.value.trim();
    if (!txt || !idle() || off()) return;
    setSend("sending");
    ta.readOnly = true;
    // question: the one the user saw, so an answer that comes second is refused, not typed as a new prompt.
    const t = S.cur, sub = S.sub, ep = S.ep, key = t.key;
    const body = { text: txt, terminal: t.tn || undefined, question: t.question || undefined };
    const r = await api(`/tasks/${enc(t.id)}/reply`, body);
    if (ep !== S.ep) return; // signed out or paired again: showPairing reset the composer
    const same = S.cur === t && S.sub === sub;
    if (r.status === 401) { if (same) { ta.readOnly = false; setSend("idle"); } return d.unauth(); }
    // Another open reset the composer already; this answer must not touch it.
    if (!same) return;
    ta.readOnly = false;
    if (!r.ok) {
      const msg = down(r) ? "Could not reach your Mac, try again"
        : r.j && r.j.error === "answered" ? "Already answered, nothing was sent"
        : REPLY_ERR[r.status] || REPLY_ERR[400];
      setSend("idle", msg);
      dropChip(); // the screen may have changed while sending: do not retry an old choice
      $("#note").textContent = msg;
      d.failed(t, r);
      return;
    }
    ta.value = ""; S.chip = null; t.question = null; setSend("sent"); counter();
    d.sent(t, key);
    later(() => { if (sendB.dataset.state === "sent") setSend("idle"); }, 1100);
  });
  // The terminal on screen or its state changed. An error stays until the next edit or send.
  const paint = () => setSend(sendB.dataset.state, comp.hasAttribute("data-err") && !over() ? $("#note").textContent : undefined);
  return { setSend, reset, paint };
}

window.NxReply = { composer };
})();
