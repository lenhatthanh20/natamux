"use strict";
(() => {
const { M, later, anim, quiet } = NxMotion;
const $ = (s, r = document) => r.querySelector(s);
const $$ = (s, r = document) => [...r.querySelectorAll(s)];
// Server text only ever goes through textContent, never innerHTML (see term.js, runs.js).
const { h, age, waitWord, stateEl, projEl, waitEl, fileRows, cap1 } = NxTerm;
const { api, down } = NxSession;
const scr = $("#screen"), enc = encodeURIComponent;

/* ---------- state ---------- */
// One object per task id, updated in place, so S.cur and the toast can compare by identity.
let T = [];
const byMap = new Map();
const needsList = () => T.filter((t) => t.state === "needs").sort((a, b) => a.at - b.at);
const S = {
  arr: [], shown: [], keys: [], paired: true, depth: 0, list: "loading", conn: "ok", cur: null, tab: "term",
  listAt: Date.now(), capAt: 0, hide: "sink", ep: 0, sub: 0, vis: 0, fq: 0, chip: null, everOk: false,
  noShell: false, justSent: false, hold: null,
};
const view = (k) => $(`[data-view=${k}]`);
// Views are layers; the depth says which is in front (0 list, 1 task, 2 file).
function layout() {
  const d = S.depth, p = !S.paired, pos = (k, v) => { view(k).dataset.pos = v; };
  if (d !== layout.d) toast.hide();
  layout.d = d;
  pos("pair", p ? "front" : "off");
  pos("list", p ? "off" : d === 0 ? "front" : "under");
  pos("task", p || d === 0 ? S.hide : d === 1 ? "front" : "back");
  pos("file", d === 2 ? "front" : "right");
  if (p || S.list !== "ok") toast.hide();
}

/* ---------- list ---------- */
const qs = NxQuestions.setup({
  api, down, box: $("#q-sec"), all: () => T, open: (id) => openTask(id), unauth: () => unauth(),
  changed: () => { if (S.list === "ok") renderList(); },
});
const list = NxTerm.listView({
  main: $("#list-secs"), tasks: () => T, depth: () => S.depth, open: (id, li) => openTask(id, li), fx: NxMotion, q: qs,
});
const rows = list.rows, renderList = list.render;
const PANELS = { loading: "#skel", ok: "#list-main", empty: "#st-empty", offline: "#st-offline", unpaired: "#st-401" };
function setList(s) {
  S.list = s;
  if (s !== "ok") toast.hide();
  for (const k in PANELS) {
    const el = $(PANELS[k]), on = k === s;
    if (on && el.hidden) {
      el.hidden = false;
      if (k === "ok") renderList(true); else anim(el, "enter");
    } else if (!on) el.hidden = true;
  }
  setConn(s === "offline" ? "retry" : s === "unpaired" ? "off" : "ok");
  if (s === "ok" || s === "empty") S.listAt = Date.now();
  // Offline, 401, empty and loading own the screen; the headline and meter would show stale counts.
  $("#hl").hidden = $("#meter").hidden = s !== "ok";
  const sum = { offline: "Mac not reachable", unpaired: "Not paired", loading: "Loading", empty: "No open tasks" }[s];
  if (sum) $("#list-sum").textContent = sum;
  if (s !== "ok") $("#nav-t").textContent = "Tasks";
  else renderList();
}
const CONN = {
  ok: ["Live", "Live: connected to your Mac"], off: ["Signed out", "Not paired"],
  retry: ["Retrying", "Retrying, cannot reach your Mac"] };
const setConn = (s) => { S.conn = s; paintLive("#dot", "#live", "#live-t", s); };
function paintLive(dot, live, txt, s) {
  const [lab, say] = CONN[s];
  $(dot).dataset.s = $(live).dataset.s = s; $(txt).textContent = lab;
  $(live).setAttribute("aria-label", say);
}
// The task header shows whether the screen reads work, whatever the list does.
const paintScreen = () => paintLive("#dot-t", "#live-tk", "#live-tk-t", S.cur && S.cur.scrErr ? "retry" : "ok");
const blip = (q = "#dot") => { if (S.conn === "ok") anim($(q + " i"), "ring"); };
const secsAgo = (at) => Math.floor((Date.now() - at) / 1000);
// One tick a second keeps the status lines and the wait ages true between polls.
setInterval(() => {
  const s = secsAgo(S.listAt), c = secsAgo(S.capAt), a = $("#t-meta .age");
  $("#list-upd").textContent = S.conn === "ok" ? "Updated " + (s < 3 ? "just now" : s + " s ago")
    : S.conn === "off" ? "This phone is signed out"
      : "Last update " + (s < 60 ? s + " s" : Math.floor(s / 60) + " m") + " ago";
  const max = S.cur && S.cur.max || NxRuns.FALLBACK_MAX;
  $("#cap-t").textContent = NxTerm.caption(S.noShell, S.capAt, Date.now(), max);
  // Choices read from an old screen go away when no read has confirmed the screen for 10 s.
  if (S.cur && S.cur.fresh && S.capAt && c > 10) { S.cur.fresh = false; refresh(); }
  if (S.cur && a && a.textContent !== age(S.cur)) {
    a.textContent = age(S.cur); anim(a, "tick");
  }
  list.tick();
}, 1000);

/* ---------- task list poll ---------- */
// Clears the open task and goes back to the list. Its draft stays (reply.js).
function dropCur() {
  S.cur = null; resetReply(); ap.reset(); stop.reset(); fol.reset();
  if (S.depth) { Object.assign(S, { depth: 0, hide: "sink" }); layout(); }
}
// The open task finished, or left the list (ended.js).
const showEnded = (t) => { renderFiles(t); ap.paint(); paintTerm(); };
const leftList = NxEnded.watch({ S, byMap, api, down, unauth: () => unauth(), drop: dropCur, reopen: (t) => fillTask(t),
  show: showEnded });
let polling = null; // the session (S.ep) that has a poll in flight; an old one never blocks a new pairing
async function pollList() {
  if (polling === S.ep || !S.paired || S.list === "unpaired") return;
  const ep = polling = S.ep; const r = await api("/tasks");
  if (polling === ep) polling = null;
  if (!S.paired || ep !== S.ep) return; // sign-out, a 401 or a new pairing came in meanwhile: this answer is old
  if (r.status === 401) return unauth();
  if (down(r) || !r.ok || !r.j) { setList("offline"); return; }
  const tasks = NxEnded.current(byMap, r.j.tasks || []);
  const arrivals = NxTerm.applyTasks(byMap, { tasks }, !S.everOk), wasOk = S.list === "ok";
  T = [...byMap.values()]; foot.count(needsList().length); qs.update(r.j.questions || []);
  leftList();
  const cur = S.cur;
  Object.assign(S, { everOk: true, listAt: Date.now() });
  if (!T.length && !qs.any()) { list.clear(); setList("empty"); }
  else if (!wasOk) setList("ok"); else { renderList(); setConn("ok"); }
  if (S.depth === 0) blip();
  // Metadata follows any shown field; the chips also follow how many tasks wait.
  if (cur && byMap.get(cur.id) === cur && S.depth >= 1) {
    const key = metaKey(cur) + needsList().length + "/" + (cur.wn || 0); // a changed wait refreshes the chips
    if (cur._k !== metaKey(cur)) fillMeta();
    if (S.pk !== key) { S.pk = key; refresh(); }
    // Every poll reads the terminals again: an agent that starts or exits in a terminal changes
    // neither the task state nor its update time, and the input cut must follow it.
    loadTask(cur); chg.load();
  }
  reconcileToast(); ap.paint(); // after the banner check: a wait that ended may leave a note
  arrivals.forEach(arrive);
}
// A task started to need you: the count has rolled; the banner follows 120 ms later, batched.
function arrive(t) {
  if (S.depth > 0 && S.cur === t) { fillMeta(); refresh(); return; }
  if (navigator.vibrate && M()) navigator.vibrate(10);
  S.arr.push(t);
  clearTimeout(arrive.b);
  arrive.b = later(() => { const a = S.arr; S.arr = []; showToast(a); }, 120);
}
// A 401 after a good session leaves the "pair again" card; a first-load 401 goes straight to the pairing form.
function unauth() {
  // A logout in flight ends this session itself; its answer shows the pairing form, after its cookie is set.
  if (!S.paired || sess.leaving()) return;
  S.ep++; nt.close(); if (!S.everOk) { showPairing(); return; }
  Object.assign(S, { hide: "sink", depth: 0 }); setList("unpaired"); layout();
}
setInterval(() => { if (!document.hidden) pollList(); }, 5000);
document.addEventListener("visibilitychange", () => { if (!document.hidden) { pollList(); loadScreen(); } });
/* ---------- arrival banner (banner.js) ---------- */
const bn = NxBanner.setup({ S, byMap, rows, scr, go(id) {
  // The destination may be gone: leave the open file only when there is a task to go to.
  if (!byMap.has(id)) return;
  if (S.depth === 2) { S.depth = 1; layout(); }
  if (S.cur && S.cur.id === id && S.depth) return;
  if (S.depth) switchTask(id); else openTask(id);
} });
const toast = bn.toast, reconcileToast = bn.reconcile, showToast = bn.show;
/* ---------- tab bar and New task (footer.js, newtask.js) ---------- */
const foot = NxFooter.setup({
  top: () => $("#list-scroll").scrollTo({ top: 0, behavior: M() ? "smooth" : "auto" }),
  next: () => { const n = needsList()[0]; if (n && S.depth === 0) openTask(n.id); },
});
const nt = NxNewTask.setup({ api, down, unauth: () => unauth(), made(task, text) {
  // A note in the banner spot, like an approval's; the next poll lists the new row.
  Object.assign(S, { shown: [], keys: [] });
  $("#toast-t").textContent = $("#toast-live").textContent = text;
  $("#toast-d").textContent = task.title || "";
  Object.assign($("#toast").dataset, { id: task.id || "", note: "1" });
  toast.show(S.depth === 0 ? toast.place([]) : "nav"); pollList();
} });
/* ---------- task view ---------- */
const term = $("#term"), linesEl = $("#lines"), ta = $("#reply"), chipsEl = $("#chips");
const fol = NxMotion.follower({
  term, pane: $("#pane-term"), pill: $("#pill"), num: $("#pill-n"),
  // No pill over Files, or over any row of a question (options, with or without a footer).
  covers: () => S.tab !== "term" || cardUnderPill(),
});
function cardUnderPill() {
  if (!pane.q) return false;
  if (NxTerm.questionLast(NxTerm.asks(S.cur), pane.q)) return true; // last block: hidden even when offscreen
  const b = $("#pill").getBoundingClientRect(), t = term.getBoundingClientRect();
  return [...linesEl.querySelectorAll(".ln-q")].some((e) => {
    const r = e.getBoundingClientRect();
    return r.bottom > Math.max(b.top - 4, t.top) && r.top < Math.min(b.bottom + 4, t.bottom);
  });
}
window.addEventListener("resize", fol.sync);
const metaKey = (t) => [t.state, t.label, t.title, t.stage, t.project].join("\u0001");
/* ---------- the terminals of the open task (pick.js) ---------- */
const termOf = (t) => (t.terms || []).find((x) => x.name === t.tn) || null;
const many = (t) => (t.terms || []).length > 1;
const GROUP = { "needs-you": "needs", working: "working", idle: "idle" };
// The header and the chips follow the terminal on screen; with one terminal the task state is used.
function face(t) {
  const x = !t.ended && many(t) && termOf(t);
  if (!x) return { state: t.state, label: t.label, stage: t.stage };
  const state = GROUP[x.group], label = state === "working" ? "Working" : x.agent ? "Idle" : "Shell";
  return { state, label, stage: x.agent && x.stage ? cap1(x.stage) : t.stage };
}
const needs = (t) => face(t).state === "needs";
// A reply goes to an agent only. No terminal known yet, or none open: as before, the daemon decides.
const canReply = (t) => !t || (!t.ended && (!(t.terms || []).length || !!(termOf(t) && termOf(t).agent)));
const cutsInput = (t, alt) => NxPick.cuts(termOf(t), alt);
const tp = NxPick.picker({
  els: { box: $("#tpick"), row: $("#tp-row"), all: $("#tp-all"), allDot: $("#tp-all-dot"), allN: $("#tp-all-n"),
    scrim: $("#tscrim"), sheet: $("#tsheet"), list: $("#ts-list") },
  fx: NxMotion, h, onPick: (name) => { if (S.cur) showTerm(S.cur, name, true); },
});
function paintTerm() {
  const t = S.cur;
  tp.render(t.terms || [], t.tn); fillMeta(); reply.paint(); stop.paint(); refresh();
}
// Shows a terminal: the old lines go, the read starts at once. The draft stays; a chip answer is
// dropped by the chips (it fits one question). A tap also confirms a draft kept after a close.
function showTerm(t, name, tap) {
  // A read that names no terminal reads terminal 1, so those two are the same screen.
  const other = (t.tn || "1") !== (name || "1");
  if (tap) S.hold = null;
  t.tn = name;
  if (other) {
    Object.assign(t, { rev: null, fresh: false, wn: (t.wn || 0) + 1 }); // wn: reads in flight are old
    Object.assign(S, { noShell: false, capAt: 0 });
    pane.rebuild([]); term.scrollLeft = 0; loadScreen();
  }
  paintTerm();
}
// A new list of terminals. The page picks on task open and when the terminal on screen closed;
// while that terminal is open it never switches by itself.
function setTerms(t, list) {
  const was = termOf(t), had = (t.terms || []).length;
  t.terms = NxPick.clean(list);
  // "Gone" needs a list that had terminals: a screen can answer before the list names its shell.
  const now = termOf(t), gone = !!had && !!t.tn && !now;
  if (t.repick || gone || !t.tn) {
    // Text typed for a terminal that closed is kept, and is not sent until the user confirms.
    if (gone && ta.value.trim()) S.hold = { from: was ? NxPick.label(was) : "Terminal " + t.tn };
    const first = t.pv !== S.vis; // the visit has its terminal from here on: screen reads may start
    t.repick = false; t.pv = S.vis; showTerm(t, NxPick.pick(t.terms, t.stage));
    if (recut(t) || first) loadScreen();
    return;
  }
  // The terminal on screen started to wait: its choices come only from a read that starts now.
  if (was && was.group !== "needs-you" && now.group === "needs-you") { t.wn = (t.wn || 0) + 1; t.fresh = false; loadScreen(); }
  if (recut(t)) loadScreen();
  paintTerm();
}
// An agent started or ended in the terminal on screen: a `same` answer has no lines to find the input area in,
// so the next read must ask without `rev`. Also on a reopened task whose last read was of the other state.
function recut(t) {
  if (!t.rev || t.cut === cutsInput(t, t.alt)) return false;
  Object.assign(t, { rev: null, wn: (t.wn || 0) + 1 });
  return true;
}
const fillSummary = (t) => { const e = $("#t-summary"); e.textContent = t.summary || ""; e.hidden = !t.summary; };
function fillMeta() {
  const t = S.cur, m = $("#t-meta"), v = face(t);
  $("#t-title").textContent = $("#f-title").textContent = t.title;
  m.replaceChildren(v.state === "needs" ? waitEl(waitWord(t)) : stateEl(v), h("span", "tid", t.id),
    h("span", "stage", cap1(v.stage || "")), projEl(t));
  if (m._k && m._k !== v.state) anim(m.firstElementChild, "pop");
  m._k = v.state; t._k = metaKey(t); fillSummary(t); NxPr.paint($("#t-pr"), t.pr);
  if ($(".age", m)) $(".age", m).textContent = age(t);
}
function setTab(k) {
  S.tab = k;
  $$("[data-seg]").forEach((b) => {
    b.setAttribute("aria-selected", String(b.dataset.seg === k));
    b.tabIndex = b.dataset.seg === k ? 0 : -1;
  });
  $("#ind").dataset.at = view("task").dataset.tab = k; // the terminal pills show on the Terminal tab only
  $$(".pane").forEach((p) => { p.dataset.on = String(p.dataset.pane === k); });
  tp.fit(); fol.sync(); chg.load();
}
const pane = NxTerm.pane({
  // An approval is answered with the bar, not with answer chips.
  term, lines: linesEl, bar: $("#panbar"), vbar: $("#vbar"), chipsEl, fol, fx: NxMotion, task: () => S.cur, sent: () => S.justSent,
  needs: () => needs(S.cur) && S.cur.waits !== "approve",
  others: () => needsList().filter((x) => x !== S.cur).length, fresh: () => !!S.cur.fresh,
});
const refresh = pane.refresh;
// Runs with a colour of their own got it from the old theme (runs.js look): draw the lines again.
NxTheme.onChange(() => { if (S.cur && S.depth > 0) pane.rebuild(S.cur.term); });
// A task's screen is "fresh" only after a read answered since it was opened; until then its cached
// question must not offer answer chips. busy and the check in loadScreen are per opening and per wait.
// No read is made before the visit has picked its terminal (t.pv): it would show another terminal.
function screenBad(t) {
  t.scrErr = true; paintScreen();
  if (t.fresh) { t.fresh = false; refresh(); }
}
async function loadScreen() {
  const t = S.cur;
  const wn = t && t.wn || 0, bk = `${S.vis}/${wn}`;
  if (!t || t.pv !== S.vis || t.busy === bk || S.depth < 1 || !S.paired) return;
  const ep = S.ep, vis = S.vis, tn = t.tn; t.busy = bk;
  // The terminal on screen, and the rev of the lines shown: the Mac sends lines only when it changed.
  // No size: the phone never sets the shell's grid (T-0498).
  const qs = [tn && "terminal=" + enc(tn), t.rev && "rev=" + enc(t.rev)].filter(Boolean).join("&");
  const r = await api(`/tasks/${enc(t.id)}/screen${qs && "?" + qs}`);
  if (t.busy === bk) t.busy = 0;
  if (S.cur !== t || ep !== S.ep || vis !== S.vis || (t.wn || 0) !== wn) return;
  if (r.status === 401) return unauth();
  S.noShell = r.status === 404;
  const good = r.ok && r.j && (r.j.same === true || Array.isArray(r.j.lines));
  if (!S.noShell && (down(r) || !good)) return screenBad(t);
  t.scrErr = false; paintScreen();
  const was = t.fresh; t.fresh = true; S.capAt = Date.now(); blip("#dot-t");
  if (S.noShell) {
    t.rev = null;
    if (t.ended) return; // the lines last read stay
    // The Mac closes the shells of a finished task at once: the old lines stay, without choices,
    // until a task read sent from now on says that this task goes on.
    if (t.term.length) t.fresh = false;
    if (tn || t.term.length) { t.lost = true; loadTask(t); } // it also says which terminals are left
    if (was !== t.fresh) refresh();
    return;
  }
  t.lost = false;
  // A shell opened after the list said none was open (the read named none, so it was terminal 1).
  if (!tn && t.terms && !t.terms.length && typeof r.j.terminal === "string") { t.tn = r.j.terminal; loadTask(t); }
  t.rev = typeof r.j.rev === "string" ? r.j.rev : null;
  const z = r.j.size || {}, alt = z.alt === true;
  if (Number.isInteger(z.cols) && z.cols > 0) { t.cols = z.cols; fitFont(); } // the lines below use its cell
  // The daemon owns the line limit; a missing or bad `max` keeps the last one.
  if (Number.isInteger(r.j.max) && r.j.max > 0) t.max = r.j.max;
  const max = t.max || NxRuns.FALLBACK_MAX;
  if (r.j.same) { if (!was) refresh(); return; }
  // Every row is drawn, the agent's input area too. t.tail is the rows of that area at the end: the
  // question rules skip them. More than max lines would shift the cursor index; the daemon never sends that.
  const full = NxRuns.screenLines(r.j.lines, alt, max), cur = r.j.lines.length <= max ? r.j.cursor : null;
  const cut = cutsInput(t, alt), tail = cut ? full.length - NxPrompt.cut(full, cur).length : 0, moved = tail !== t.tail;
  Object.assign(t, { cut, alt, tail }); const m = NxTerm.merge(t.term, full, full.length >= max);
  if (m.mode === "append") pane.append(m.added); else if (m.mode === "rebuild") pane.rebuild(full);
  else if (!was || moved) refresh(); // same lines as the cache: the choices come back now
}
setInterval(() => {
  if (!document.hidden) { loadScreen(); if (S.cur && S.cur.filesErr && S.depth && S.paired) loadTask(S.cur); }
}, 3000);
const renderFiles = (t) => $("#files").replaceChildren(...fileRows(t.files, t.filesErr));
const chg = NxChanges.setup({ S, api, h, unauth: () => unauth(), box: $("#changes"), sum: $("#changes-sum") });
// One read gives the stage files and the terminals. A failed load is shown and retried by the
// screen poll; busy and the result are per opening.
async function loadTask(t) {
  if (t.fbusy === S.vis) return; const ep = S.ep, vis = S.vis, lost = t.lost; t.fbusy = vis;
  const r = await api(`/tasks/${enc(t.id)}`); if (t.fbusy === vis) t.fbusy = 0;
  if (ep !== S.ep || vis !== S.vis) return;
  if (r.status === 401) return unauth();
  if (t.ended) return; // an answer from before the end
  t.filesErr = !r.ok || !r.j;
  t.files = t.filesErr ? [] : Array.isArray(r.j.files) ? r.j.files : []; // on a failed read an old list must not look current
  if (!t.filesErr) Object.assign(t, { approve: r.j.approve || null, summary: r.j.summary || "", question: r.j.question || null,
    pr: r.j.pr || null });
  if (S.cur !== t) return;
  if (!t.filesErr && NxEnded.end(S, t, r.j)) return showEnded(t);
  // No shell was found before this read was sent, none since, and the task goes on.
  if (lost && t.lost && !t.filesErr && t.term.length) pane.rebuild([]);
  // The list poll reloads every 5 s: redraw the rows only when they changed.
  const fk = JSON.stringify([t.files, t.filesErr]);
  if (t.fk !== fk || t.fv !== vis) { Object.assign(t, { fk, fv: vis }); renderFiles(t); }
  ap.paint(); fillSummary(t);
  if (!t.filesErr) setTerms(t, r.j.terminals);
}
// Header and composer float over the terminal; keep its padding in step with their height.
const dock = new ResizeObserver(() => {
  const v = view("task");
  v.style.setProperty("--hh", $("#th").offsetHeight + "px");
  v.style.setProperty("--ch", $("#composer").offsetHeight + "px");
  // When the dock grows (chips, hint, a longer reply) the end of the terminal stays in view.
  if (fol.follow && S.depth >= 1) fol.end(true);
  fol.sync(); // the pill moved with --ch: it must not sit over a question line
});
[$("#th"), $("#composer")].forEach((e) => dock.observe(e));
// The shell's grid in a font that fits the phone's width (the last read's columns).
function fitFont() {
  const c = S.cur && S.cur.cols, cell = c && NxTerm.fitFont(term, linesEl, $("#gauge"), c);
  if (cell) pane.cell(cell);
}
["resize", "orientationchange"].forEach((e) => addEventListener(e, fitFont));
document.fonts.addEventListener("loadingdone", fitFont); // the cell width is the font's: Lilex comes after the first paint
function fillTask(t) {
  Object.assign(S, { cur: t, justSent: false, noShell: false, capAt: 0, vis: S.vis + 1, hold: null });
  t.fresh = false; t.scrErr = false; t.repick = true; paintScreen(); // every visit picks its terminal again
  S.pk = null; // every opening re-checks the pane against the next list poll
  // The terminals of the last visit give the pick at once; with none, the lines and the first
  // screen read wait for the list answer (setTerms).
  const known = (t.terms || []).length > 0, name = known ? NxPick.pick(t.terms, t.stage) : null;
  if (!known || (t.tn || "1") !== (name || "1")) Object.assign(t, { term: [], rev: null });
  t.tn = name; t.pv = known ? S.vis : 0;
  $("#f-id").textContent = $("#back-file-l").textContent = t.id;
  $("#t-meta")._k = face(t).state; fol.reset(); term.scrollLeft = 0; fitFont(); pane.show(t); renderFiles(t); chg.paint(t);
  resetReply(); ap.reset(); stop.reset(); // a reply still on its way belongs to the old open
  tp.reset(); paintTerm();
  requestAnimationFrame(() => { fol.end(true); fol.fades(); }); loadScreen(); loadTask(t); chg.load();
}
/* ---------- open and close: the row grows into the task page; with no row on screen the page rises ---------- */
const mo = $("#morph"), boxOf = (li) => (S.list === "ok" ? NxMotion.rowBox(li, scr) : null);
function openTask(id, li) {
  const t = byMap.get(id), v = view("task"), row = li || rows[id];
  if (!t) return;
  const b = M() && S.depth === 0 && S.paired ? boxOf(row) : null;
  quiet([$("#panes"), $(".seg"), v], () => {
    setTab("term"); fillTask(t);
    v.classList.remove("mo-in", "mo-out");
    S.hide = b ? "off" : "sink";
    layout();
  });
  // The reply field is not focused: the iOS keyboard would cover the terminal.
  if (b) NxMotion.grow(mo, row, b, v);
  S.paired = true; S.depth = 1; layout();
  loadScreen(); // fillTask ran at depth 0, where the screen is not loaded
}
function closeTask() {
  const v = view("task"), li = S.cur && rows[S.cur.id], lv = view("list"); let b = null;
  // Measure the row where it will be once the list is back at full size.
  if (M() && li) quiet([lv], () => { lv.dataset.pos = "front"; b = boxOf(li); lv.dataset.pos = "under"; });
  S.hide = b ? "off" : "sink";
  if (b) NxMotion.shrink(mo, li, b, v);
  S.depth = 0; layout();
}
function switchTask(id) {
  const t = byMap.get(id), parts = [$("#th-body"), $("#panes")];
  if (!t) return;
  if (!M()) { setTab("term"); fillTask(t); return; }
  parts.forEach((p) => anim(p, "swap-out"));
  const from = S.cur, vis = S.vis;
  later(() => {
    // Cancelled: the visit ended, the user left task depth, or the destination left the list.
    const stale = S.cur !== from || S.vis !== vis || S.depth !== 1 || !byMap.has(id);
    if (stale) { parts.forEach((p) => p.classList.remove("swap-out")); return; }
    quiet([$("#panes"), $(".seg")], () => setTab("term"));
    fillTask(t);
    parts.forEach((p) => { p.classList.remove("swap-out"); anim(p, "swap-in"); });
  }, 160);
}
async function openFile(n) {
  const t = S.cur;
  $("#f-name").textContent = $("#f-name-s").textContent = n;
  $("#doc").textContent = "Loading...";
  $("#doc-cut").hidden = true;
  $("#file-scroll").scrollTop = 0;
  foldFile();
  S.depth = 2; layout();
  const ep = S.ep, q = ++S.fq, r = await api(`/tasks/${enc(t.id)}/files/${enc(n)}`);
  if (S.cur !== t || ep !== S.ep || q !== S.fq) return;
  if (r.status === 401) return unauth();
  $("#doc-cut").hidden = !(r.ok && r.j && r.j.truncated === true);
  // textContent only: file text is never parsed as HTML.
  $("#doc").textContent = r.ok && r.j && typeof r.j.text === "string" ? r.j.text
    : down(r) ? "Could not reach your Mac." : "This file could not be loaded.";
}
$("#back-task").addEventListener("click", closeTask);
$("#back-file").addEventListener("click", () => { S.depth = 1; layout(); });
$("#files").addEventListener("click", (e) => {
  const b = e.target.closest("[data-file]");
  if (b) openFile(b.dataset.file);
});
$$("[data-seg]").forEach((b) => b.addEventListener("click", () => setTab(b.dataset.seg)));
$(".seg").addEventListener("keydown", (e) => {
  if (!["ArrowLeft", "ArrowRight"].includes(e.key)) return;
  const o = $$("[data-seg]").find((b) => b.dataset.seg !== S.tab);
  o.focus(); setTab(o.dataset.seg);
});
$$("[data-edge]").forEach((edge) => {
  const k = edge.dataset.edge;
  NxMotion.edgeSwipe(edge, k, view(k), view(k === "task" ? "list" : "task"), (pop) => {
    if (pop) { if (k === "task") { S.hide = "right"; S.depth = 0; } else S.depth = 1; }
    layout();
  });
});
// Pull to refresh and the large title fold on the list; the title fold on a file.
const holdRefresh = NxMotion.pullRefresh({
  sc: $("#list-scroll"), pull: $("#pull"), ai: $("#ai"), can: () => S.list === "ok",
  run: async () => { await pollList(); blip(); },
});
NxMotion.fold($("#list-scroll"), $("#nav-list"));
const foldFile = NxMotion.fold($("#file-scroll"), $("#nav-file"));
const retryNow = () => { if (S.list === "offline") setList("loading"); pollList(); };
$("#refresh").addEventListener("click", () => {
  anim($("#refresh .ic"), "spin1");
  if (S.list !== "ok") { if (S.list !== "unpaired") retryNow(); return; }
  $("#list-scroll").scrollTo({ top: 0 });
  holdRefresh();
});
$("#try-now").addEventListener("click", retryNow);
/* ---------- reply (reply.js) ---------- */
const reply = NxReply.composer({
  S, api, down, later, unauth, canReply: () => canReply(S.cur), many: () => !!S.cur && many(S.cur),
  waits: () => needs(S.cur),
  // An agent on no stage has a wait of its own; the question of the task is of the stage's agent.
  question: () => (S.cur ? termOf(S.cur)?.wait ?? S.cur.question : undefined),
  target: () => { const x = S.cur && termOf(S.cur); return x ? NxPick.label(x) : null; },
  next: () => { const n = needsList().find((x) => x !== S.cur); if (n) switchTask(n.id); },
  sent(t, key) {
    // Hold only the wait that was answered: a poll may already show a newer wait or failure.
    if (t.state === "needs" && t.key === key) {
      Object.assign(t, { state: "working", label: "Working", hold: Date.now() + 8000, holdKey: key });
      renderList();
    }
    // The answered terminal works again; the next list of terminals says what it does then.
    const x = termOf(t); if (x && x.group === "needs-you") x.group = "working";
    S.justSent = true; paintTerm();
    setTimeout(loadScreen, 700); // the Mac echoes the answer; pick it up before the next poll
  },
  failed(t, r) {
    if (down(r)) setConn("retry");
    // No agent there, or the terminal closed while the reply was on its way: read the terminals again.
    if (r.status === 409 || r.status === 404) loadTask(t);
  },
});
const setSend = reply.setSend, resetReply = reply.reset;
/* ---------- approve or send back (approve.js) ---------- */
const ap = NxApprove.setup({
  S, api, down, unauth, toast, reload: (t) => { loadTask(t); pollList(); },
  // The answer's row is on the task already; the next poll and task read confirm it.
  done(t) { S.tk = t.key; renderList(); fillMeta(); refresh(); loadTask(t); },
});
/* ---------- stop the agent on screen (stop.js) ---------- */
const stop = NxStop.setup({
  S, api, down, unauth, note: ap.note, term: () => termOf(S.cur), reload: loadTask,
  sent: () => setTimeout(() => { pollList(); loadScreen(); }, 1000), // Codex's hook needs a moment
});
/* ---------- pairing and sign out (session.js) ---------- */
function showPairing() {
  Object.assign(S, { paired: false, depth: 0, hide: "sink", everOk: false, cur: null, ep: S.ep + 1 });
  resetReply(); reply.clear(); ap.clear(); stop.reset(); fol.reset(); byMap.clear(); T = []; list.clear(); sess.reset(); nt.close(); foot.count(0);
  layout();
}
const sess = NxSession.setup({
  paired: () => {
    Object.assign(S, { paired: true, depth: 0, everOk: false, ep: S.ep + 1 });
    setList("loading"); layout(); pollList();
  },
  ended: showPairing,
});
$("#to-pair").addEventListener("click", () => { if (!sess.leaving()) showPairing(); });
layout(); sess.paint(); setSend("idle"); setList("loading");
requestAnimationFrame(() => requestAnimationFrame(() => scr.classList.remove("boot"))); pollList();
})();
