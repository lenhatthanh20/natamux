"use strict";
// The reply to the agent on screen: the field, Send and its states, the answer chips that fill the
// field, the drafts, and the notes under it. A reply goes to the terminal on screen, and only to an agent.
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

// Unsent text, one per task and terminal, in this page's memory only: a reload drops it. Each keeps
// the question it was typed for, so it is not offered as the answer of a newer one. waits(): the
// terminal on screen waits for the user, so question(), the one its agent asks now, is its own.
function draftKeeper({ S, ta, waits, question }) {
  const saved = new Map();
  let at = null, asked; // whose text the field holds; its question (undefined: the task was not read yet)
  let names = new Set(); // every name the text in the field was kept under since it was put there
  // A chip's answer is not typed text: it fits one question and is never kept.
  const save = () => {
    if (!at || S.chip) return;
    if (ta.value) saved.set(at, { text: ta.value, asked }); else saved.delete(at);
  };
  // The field follows the task and terminal on screen. true: it changed.
  function follow() {
    const t = S.cur, key = t && `${t.id}/${t.tn || ""}`;
    if (!key || key === at) return false;
    const there = saved.get(key);
    // The text moves with the view when its terminal closed (S.hold), or was not known while it was typed.
    if ((S.hold || at === `${t.id}/`) && ta.value.trim()) {
      if (there && there.text !== ta.value) ta.value += "\n" + there.text;
      saved.delete(at); at = key; names.add(key); save();
    } else {
      at = key; names = new Set([key]); S.chip = null;
      ta.value = there ? there.text : ""; asked = there && there.asked;
    }
    return true;
  }
  return {
    follow,
    names: () => names,
    // An edit or a confirm: the text is for the question on screen now.
    typed() { asked = question(); save(); },
    stale() {
      const q = question();
      return !S.chip && asked !== undefined && !!q && q !== asked && ta.value.trim() !== "" && waits();
    },
    // Text that reached the Mac is no draft any more, also when it moved to another name (`under`
    // is the set names() gave at the send, and it grows) or the user left and came back.
    // true: the field still held it and lost it.
    sent(under, text) {
      for (const k of under) if (saved.get(k)?.text.trim() === text) saved.delete(k);
      const v = ta.value.trim();
      // A move onto a name with its own text adds that text after the sent one: it stays.
      if (!under.has(at) || (v !== text && !(under.size > 1 && v.startsWith(text + "\n")))) return false;
      ta.value = v.slice(text.length).trim(); save();
      return true;
    },
    // The open task changed: the field is no one's until follow().
    leave() { at = null; asked = undefined; },
    clear() { saved.clear(); },
  };
}

// The note over a text that is not sent until the user confirms it: its terminal closed on the Mac,
// or the agent asks another question now.
function paintHold({ S, d, comp, draft }) {
  const closed = S.hold, hold = closed || draft.stale(), to = closed && d.canReply() && d.target();
  $("#hold").hidden = !hold;
  comp.toggleAttribute("data-off", !hold && !d.canReply());
  if (!hold) return;
  $("#hold-t").textContent = closed ? `${closed.from} closed on the Mac.` : "The question changed.";
  $("#hold-d").textContent = "Your text is kept." + (to ? ` This is now ${to}.` : "");
  $("#hold-go").hidden = closed ? !to : !d.canReply();
  $("#hold-go").textContent = !closed ? "Use it for this question" : to ? `Send to ${to}` : "";
}

// The submit of the reply form.
function sender({ d, comp, ta, sendB, draft, setSend, counter, idle, off, dropChip }) {
  const { S, api, down, later } = d;
  return async (e) => {
    e.preventDefault(); dropChip();
    const txt = ta.value.trim();
    if (!txt || !idle() || off()) return;
    setSend("sending");
    ta.readOnly = true;
    // question: the one the user saw, so an answer that comes second is refused, not typed as a new prompt.
    const t = S.cur, sub = S.sub, ep = S.ep, key = t.key, under = draft.names();
    const body = { text: txt, terminal: t.tn || undefined, question: t.question || undefined };
    const r = await api(`/tasks/${enc(t.id)}/reply`, body);
    if (ep !== S.ep) return; // signed out or paired again: showPairing reset the composer
    // A hold was for this text, so it goes with it.
    if (r.ok && draft.sent(under, txt)) { S.hold = null; counter(); setSend(sendB.dataset.state); }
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
    S.chip = null; t.question = null; setSend("sent"); counter();
    d.sent(t, key);
    later(() => { if (sendB.dataset.state === "sent") setSend("idle"); }, 1100);
  };
}

// d.S is the page state (cur, chip, hold, sub, ep). d.canReply(): an agent runs in the terminal on
// screen. d.target(): the label of that terminal, or null. d.many(): the task has several terminals.
// d.waits(): that terminal waits for the user. d.question(): the name of the question its agent asks,
// undefined before the task was read. Only to compare: a reply sends the question of the task.
// d.sent(t, key) and d.failed(t, r) run after the answer of a reply; d.next() opens the next waiting task.
function composer(d) {
  const { S } = d, comp = $("#composer"), ta = $("#reply"), sendB = $("#send"), chipsEl = $("#chips");
  const draft = draftKeeper({ S, ta, waits: d.waits, question: d.question });
  const idle = () => sendB.dataset.state === "idle";
  const over = () => !!NxTerm.overLimit(ta.value, MAX_REPLY);
  const off = () => ta.value.trim() === "" || over() || !d.canReply() || !!S.hold || draft.stale();
  // "Done" or "Cancelled": the task ended while it was open (ended.js).
  const ended = () => (S.cur && S.cur.ended) || "";
  // Safari has no field-sizing: grow by hand, capped at 120 px.
  function counter() {
    if (!CSS.supports("field-sizing", "content")) {
      ta.style.height = "auto"; ta.style.height = Math.min(120, ta.scrollHeight) + "px";
    }
    $("#cnt").textContent = `${[...ta.value.trim()].length} / ${MAX_REPLY}`;
    if (idle()) sendB.disabled = off();
    paintHold({ S, d, comp, draft }); // a chip pick takes a held text out of the field
  }
  const NOTE = () => {
    if (ended()) return `This task is ${ended().toLowerCase()}. Nothing can be sent.`;
    if (!d.canReply()) return "No agent runs in this terminal";
    if (over()) return "Too long to send";
    const to = d.many() && d.target();
    if (fine.matches) return (to ? `Goes to ${to} · ` : "") + "Enter sends, Shift+Enter adds a line";
    return to ? `Goes to ${to} · pasted into the terminal, then Enter` : "Pasted into the terminal, then Enter";
  };
  function setSend(s, msg) {
    sendB.dataset.state = s;
    comp.toggleAttribute("data-busy", s !== "idle");
    // An error stays on screen, whatever has focus, until the next edit or send.
    comp.toggleAttribute("data-err", s === "idle" && (!!msg || over()));
    // The text of an ended task stays readable, so it can be copied.
    ta.disabled = !d.canReply() && !(ended() && ta.value);
    if (ended()) ta.readOnly = true;
    sendB.disabled = s !== "idle" || off();
    $("#note").textContent = msg || (s === "sent" ? "Sent to the terminal" : s === "sending" ? "Sending" : NOTE());
    paintHold({ S, d, comp, draft });
  }
  // A reply still on its way belongs to the old open. The drafts stay.
  function reset() { S.sub++; S.hold = null; ta.readOnly = false; ta.value = ""; draft.leave(); counter(); setSend("idle"); }

  const { pressChips, dropChip } = chipRules({ S, ta, sendB, chipsEl, comp, counter, NOTE, idle, next: d.next });
  ta.addEventListener("input", () => {
    if (S.chip && ta.value !== S.chip.v) S.chip = null;
    S.hold = null; draft.typed(); // an edit confirms the terminal and the question now on screen
    counter(); pressChips();
    if (idle()) { comp.toggleAttribute("data-err", over()); $("#note").textContent = NOTE(); }
  });
  // On touch, Return adds a line and only the Send button sends.
  ta.addEventListener("keydown", (e) => {
    if (e.key !== "Enter" || e.shiftKey || e.isComposing || !fine.matches) return;
    e.preventDefault(); comp.requestSubmit();
  });
  // Keep focus off Send: a focused Send shows the hint, the row moves up before release and the tap is lost.
  sendB.addEventListener("mousedown", (e) => e.preventDefault());
  // After a closed terminal the button sends; after a new question it only lets Send work again.
  $("#hold-go").addEventListener("click", () => {
    const closed = S.hold;
    S.hold = null; draft.typed(); // the text is for the terminal and the question now on screen
    setSend("idle");
    if (closed) comp.requestSubmit();
  });
  comp.addEventListener("submit", sender({ d, comp, ta, sendB, draft, setSend, counter, idle, off, dropChip }));
  // The terminal on screen or its state changed. An error stays until the next edit, send or draft.
  function paint() {
    const moved = draft.follow();
    if (moved) { counter(); pressChips(); }
    const err = !moved && comp.hasAttribute("data-err") && !over();
    setSend(sendB.dataset.state, err ? $("#note").textContent : undefined);
  }
  return { setSend, reset, paint, clear: draft.clear };
}

const api = { composer, draftKeeper };
if (typeof module !== "undefined") module.exports = api;
else window.NxReply = api;
})();
