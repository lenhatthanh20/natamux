"use strict";
// The first page's subtask parts: the questions that wait for a parent, each with its answer row, and
// the subtasks listed under their parent.
(() => {
const { h, ic, age, cap1, waitEl, overLimit } = NxTerm, { anim, later } = NxMotion;
const $ = (s, r = document) => r.querySelector(s);
const enc = encodeURIComponent, fine = matchMedia("(pointer: fine)");
const MAX = 4000, FINISHED = ["done", "cancelled"];

const agoOf = (iso) => {
  const at = Date.parse(iso), m = Math.floor((Date.now() - at) / 60000);
  if (!at) return "";
  return m < 1 ? " just now" : m < 60 ? ` ${m} min ago` : m < 1440 ? ` ${Math.floor(m / 60)} h ago` : ` ${Math.floor(m / 1440)} d ago`;
};
// The refusal of a late answer (409): who was first, when, and what they said.
function lateText(q, j) {
  const who = j.by === "parent" ? `${q.parent} answered` : j.by === "terminal" ? "It was answered in the terminal"
    : j.by === "owner" ? "You answered" : "It was answered already";
  return `${who}${agoOf(j.at)}${j.answer ? `: “${j.answer}”` : "."} Your text is still here.`;
}

function sendButton() {
  const b = h("button", "send");
  b.type = "submit"; b.dataset.state = "idle"; b.disabled = true;
  b.setAttribute("aria-label", "Send");
  b.append(h("span", "send-bg"), h("span", "send-okbg"), ic("send", "si-idle"), ic("spin", "si-busy"), ic("tick", "si-ok"));
  return b;
}

// d.box: the section. d.all(): the tasks of the list. d.open(id): opens a task. d.changed(): draws the
// list and its counts again.
function setup(d) {
  const cards = new Map(), gone = new Set(), ul = $("ul", d.box), cnt = $(".q-n", d.box);
  const open = () => [...cards.values()].filter((c) => !c.closed);
  const byId = (id) => d.all().find((t) => t.id === id);

  function paint() {
    d.box.hidden = !cards.size;
    cnt.textContent = String(open().length);
    cnt.setAttribute("aria-label", `${open().length} waiting`);
  }
  function drop(c) {
    gone.add(c.q.id); cards.delete(c.q.id); c.li.remove(); paint(); d.changed();
  }
  // The question has its answer, and not this one: the text stays until Close.
  function close(c, why) {
    c.closed = true;
    const late = h("div", "q-late"), x = h("button", "", "Close");
    late.setAttribute("role", "alert");
    x.type = "button";
    x.addEventListener("click", () => drop(c));
    late.append(h("b", "", "Too late. Nothing was sent."), h("span", "", why), x);
    $(".wait", c.li).replaceWith(h("span", "q-closed", "Closed"));
    c.form.before(late);
    c.state("idle"); paint(); d.changed();
  }
  function card(q) {
    const li = h("li", "q-li"), top = h("div", "row-top"), meta = h("div", "row-meta"), form = h("form", "comp-row");
    const ta = h("textarea", "comp-input"), send = sendButton(), note = h("p", "q-note");
    const c = { q, li, form, ta, closed: false };
    const label = `Answer ${q.task}`, NOTE = `${q.task} gets your answer, and ${q.parent} is told.`;
    const idle = () => send.dataset.state === "idle";
    li.dataset.q = q.id;
    top.append(h("b", "row-title", q.title), waitEl(""));
    meta.append(h("span", "tid", q.task), h("span", "", `asks ${q.parent}`), h("span", "stage", cap1(q.stage || "")));
    ta.rows = 1; ta.placeholder = label; ta.setAttribute("aria-label", label);
    form.append(ta, send);
    li.append(top, meta, h("p", "q-text", q.text), form, note);
    c.state = (s, err) => {
      const over = overLimit(ta.value, MAX);
      send.dataset.state = s;
      send.disabled = c.closed || s !== "idle" || !!over || ta.value.trim() === "";
      ta.readOnly = s !== "idle";
      li.toggleAttribute("data-err", !!(err || over));
      note.textContent = c.closed ? "This question is closed." : err || (over ? `Too long to send: ${over}`
        : s === "sending" ? "Sending" : s === "sent" ? "Sent" : NOTE);
    };
    c.age = () => { const a = $(".age", li), t = age({ at: Date.parse(q.at) || Date.now() }); if (a && a.textContent !== t) a.textContent = t; };
    ta.addEventListener("input", () => {
      // Safari has no field-sizing: grow by hand, capped at 120 px as the composer.
      if (!CSS.supports("field-sizing", "content")) {
        ta.style.height = "auto"; ta.style.height = Math.min(120, ta.scrollHeight) + "px";
      }
      c.state("idle");
    });
    // On touch, Return adds a line and only the Send button sends.
    ta.addEventListener("keydown", (e) => {
      if (e.key !== "Enter" || e.shiftKey || e.isComposing || !fine.matches) return;
      e.preventDefault(); form.requestSubmit();
    });
    form.addEventListener("submit", async (e) => {
      e.preventDefault();
      if (send.disabled || !idle()) return;
      c.state("sending");
      const r = await d.api(`/tasks/${enc(q.parent)}/answers`, { question: q.id, text: ta.value.trim() });
      if (cards.get(q.id) !== c) return; // signed out meanwhile
      if (r.status === 401) { c.state("idle"); d.unauth(); return; }
      if (r.ok) { ta.value = ""; c.closed = true; c.state("sent"); note.textContent = "Sent"; paint(); d.changed(); later(() => drop(c), 1100); return; }
      if (r.j && r.j.error === "answered") { close(c, lateText(q, r.j)); return; }
      c.state("idle", d.down(r) ? "Could not reach your Mac, try again" : "The answer was not accepted");
    });
    c.state("idle"); c.age();
    return c;
  }

  // The open questions of a list answer, oldest first.
  function update(list) {
    const live = new Set(list.map((q) => q.id));
    for (const id of [...gone]) if (!live.has(id)) gone.delete(id); // a poll older than the answer may still list it
    for (const c of [...cards.values()]) {
      if (live.has(c.q.id) || c.closed || c.li.querySelector(".send").dataset.state !== "idle") continue;
      if (c.ta.value.trim()) close(c, "It was answered already. Your text is still here."); else drop(c);
    }
    for (const q of list) {
      if (cards.has(q.id) || gone.has(q.id)) continue;
      const c = card(q);
      cards.set(q.id, c); ul.append(c.li); anim(c.li, "enter");
    }
    paint();
  }

  // A subtask shows under its parent only, except while it waits for you itself.
  const waits = (t) => t.state === "needs" && !["failed", "blocked"].includes(t.raw);
  const nested = (t) => !!t.parent && !waits(t) && !!byId(t.parent);
  // Questions the count of the tasks that need you does not hold yet.
  const extra = () => open().filter((c) => { const t = byId(c.q.task); return !t || t.state !== "needs"; }).length;

  function kid(s) {
    const li = h("li"), listed = !!byId(s.id), b = h(listed ? "button" : "div", "kid"), top = h("span", "row-top");
    const asks = open().find((c) => c.q.task === s.id), state = cap1(s.state);
    if (listed) { b.type = "button"; b.addEventListener("click", () => d.open(s.id)); }
    const word = asks ? waitEl("Asks") : h("span", "k-state", state);
    if (asks) $(".age", word).textContent = age({ at: Date.parse(asks.q.at) || Date.now() });
    word.dataset.s = s.state;
    top.append(h("span", "kid-t", s.title), word);
    const line = [s.id, FINISHED.includes(s.state) ? "" : cap1(s.stage || ""), asks ? state : "", s.pr, asks ? "" : s.note];
    b.append(top, h("span", "k2", line.filter(Boolean).join(" · ")));
    li.dataset.task = s.id;
    li.append(b);
    return li;
  }
  // The part of a parent's row under its meta line: "1 of 5 done", then a line per subtask.
  function kids(li, t) {
    const subs = t.subs || [], key = JSON.stringify([subs, t.raw, open().map((c) => [c.q.id, age({ at: Date.parse(c.q.at) })]),
      subs.map((s) => !!byId(s.id))]);
    if (li._kids === key && (!subs.length || $(".kids", li))) return;
    li._kids = key;
    li.querySelectorAll(".kids,.k-done").forEach((e) => e.remove());
    li.classList.toggle("has-kids", subs.length > 0);
    li.dataset.s = t.state;
    if (!subs.length) return;
    const done = subs.filter((s) => s.state === "done").length, list = h("ul", "kids"), st = $(".row-meta .state", li);
    if (st) { st.textContent = cap1(t.raw || ""); st.dataset.s = t.raw; }
    $(".row-meta", li).append(h("span", "k-done", `${done} of ${subs.length} done`));
    list.append(...subs.map(kid));
    li.append(list);
  }
  const tick = () => cards.forEach((c) => c.age());
  const clear = () => { cards.clear(); gone.clear(); ul.replaceChildren(); paint(); };
  return { update, nested, extra, kids, tick, clear, any: () => cards.size > 0 };
}

const api = { lateText, setup };
if (typeof module !== "undefined") module.exports = api;
else window.NxQuestions = api;
})();
