"use strict";
(() => {
const { M, later, anim, quiet } = NxMotion;
const $ = (s, r = document) => r.querySelector(s);
const $$ = (s, r = document) => [...r.querySelectorAll(s)];
// Server text only ever goes through textContent, never innerHTML (see term.js).
const { h, ic, age, stateEl, projEl, waitEl, fileRows } = NxTerm;
const fine = matchMedia("(pointer: fine)"), scr = $("#screen"), enc = encodeURIComponent;

// status 0 = the Mac cannot be reached. The device cookie is HttpOnly, so this code never sees it.
async function api(path, body) {
  // The timeout covers the body too: a request held open by a sleeping Mac ends and frees its busy flag.
  const signal = AbortSignal.timeout(10000);
  const init = body === undefined ? { credentials: "same-origin", signal }
    : { method: "POST", credentials: "same-origin", signal, headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body) };
  let r, j = null;
  try { r = await fetch(path, init); } catch { return { status: 0, j }; }
  try { j = await r.json(); } catch { /* empty or non-JSON body */ }
  return { status: r.status, ok: r.ok, j };
}
const down = (r) => r.status === 0 || r.status >= 500;

/* ---------- state ---------- */
// One object per task id, updated in place, so S.cur and the toast can compare by identity.
let T = [];
const byMap = new Map();
const KIND = { "needs-you": "needs", working: "working", idle: "idle" };
const cap1 = (s) => s.charAt(0).toUpperCase() + s.slice(1).replace(/-/g, " ");
const needsList = () => T.filter((t) => t.state === "needs").sort((a, b) => a.at - b.at);
const S = {
  arr: [], shown: [], paired: true, depth: 0, list: "loading", conn: "ok", cur: null, tab: "term",
  listAt: Date.now(), capAt: Date.now(), hide: "sink", ep: 0, everOk: false, noShell: false, justSent: false,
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
const list = NxTerm.listView({
  main: $("#list-main"), tasks: () => T, depth: () => S.depth, open: (id, li) => openTask(id, li), fx: NxMotion,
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
  retry: ["Retrying", "Retrying, cannot reach your Mac"],
};
function setConn(s) {
  S.conn = s;
  const [lab, say] = CONN[s];
  ["#dot", "#dot-t"].forEach((q) => { $(q).dataset.s = s; });
  [["#live", "#live-t"], ["#live-tk", "#live-tk-t"]].forEach(([a, b]) => {
    $(a).dataset.s = s;
    $(b).textContent = lab;
    $(a).setAttribute("aria-label", say);
  });
}
const blip = (q = "#dot") => { if (S.conn === "ok") anim($(q + " i"), "ring"); };
const secsAgo = (at) => Math.floor((Date.now() - at) / 1000);
// One tick a second keeps the status lines and the wait ages true between polls.
setInterval(() => {
  const s = secsAgo(S.listAt), c = secsAgo(S.capAt), a = $("#t-meta .age");
  $("#list-upd").textContent = S.conn === "ok" ? "Updated " + (s < 3 ? "just now" : s + " s ago")
    : S.conn === "off" ? "This phone is signed out"
      : "Last update " + (s < 60 ? s + " s" : Math.floor(s / 60) + " m") + " ago";
  $("#cap").textContent = S.noShell ? "The terminal is not open on the Mac"
    : "Last 80 lines, updated " + (c < 2 ? "just now" : c + " s ago");
  if (S.cur && S.cur.state === "needs" && a && a.textContent !== age(S.cur)) {
    a.textContent = age(S.cur);
    anim(a, "tick");
  }
  list.tick();
}, 1000);

/* ---------- task list poll ---------- */
// Merge the answer into the task objects. Returns the tasks that just started to need you.
function applyTasks(j) {
  const arrivals = [], seen = new Set(), first = !S.everOk;
  (j.tasks || []).forEach((a) => {
    seen.add(a.id);
    const st = KIND[a.group] || "idle", at = Date.parse(a.since || a.updatedAt) || Date.now();
    const label = st === "working" ? "Working" : cap1(String(a.state || "idle"));
    let t = byMap.get(a.id);
    if (!t) {
      t = { id: a.id, term: [], files: [], state: st };
      byMap.set(a.id, t);
      if (st === "needs" && !first) arrivals.push(t);
    } else if (!(t.hold > Date.now() && st === "needs")) {
      // After a reply the agent may still look like it waits for a moment; keep "working" until the hold ends.
      if (t.state !== "needs" && st === "needs") arrivals.push(t);
      t.state = st;
    }
    Object.assign(t, { title: a.title, project: a.project || "", stage: a.stage || "", label, at });
  });
  for (const id of [...byMap.keys()]) if (!seen.has(id)) byMap.delete(id);
  T = [...byMap.values()];
  return arrivals;
}
// The open task left the list (done or cancelled on the Mac): clear it and its reply, back to the list.
function dropCur() {
  S.cur = null; S.sub++; ta.readOnly = false; ta.value = ""; counter(); setSend("idle");
  fol.reset(); // an unseen-lines pill must not outlive its task: cardUnderPill reads S.cur
  if (S.depth) { Object.assign(S, { depth: 0, hide: "sink" }); layout(); }
}
let polling = false;
async function pollList() {
  if (polling || !S.paired || S.list === "unpaired") return;
  const ep = S.ep; polling = true; const r = await api("/tasks"); polling = false;
  if (!S.paired || ep !== S.ep) return; // a 401 came in meanwhile: this answer is old
  if (r.status === 401) return unauth();
  if (down(r) || !r.ok || !r.j) { setList("offline"); return; }
  const arrivals = applyTasks(r.j), wasOk = S.list === "ok";
  if (S.cur && !byMap.has(S.cur.id)) dropCur();
  const cur = S.cur;
  Object.assign(S, { everOk: true, listAt: Date.now() });
  if (!T.length) { list.clear(); setList("empty"); } else if (!wasOk) setList("ok"); else { renderList(); setConn("ok"); }
  if (S.depth === 0) blip();
  // Metadata follows any shown field; the chips also follow how many tasks wait.
  if (cur && S.depth >= 1) {
    const key = metaKey(cur) + needsList().length;
    if (cur._k !== metaKey(cur)) fillMeta();
    if (S.pk !== key) { S.pk = key; refresh(); }
  }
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
  if (!S.paired) return;
  S.ep++;
  if (!S.everOk) { showPairing(); return; }
  Object.assign(S, { hide: "sink", depth: 0 });
  setList("unpaired");
  layout();
}
setInterval(() => { if (!document.hidden) pollList(); }, 5000);
document.addEventListener("visibilitychange", () => { if (!document.hidden) { pollList(); loadScreen(); } });

/* ---------- toast ---------- */
const toast = NxMotion.toast($("#toast"), scr, () => {
  const id = $("#toast").dataset.id;
  toast.hide();
  if (S.depth === 2) { S.depth = 1; layout(); }
  if (!byMap.has(id) || (S.cur && S.cur.id === id && S.depth)) return;
  if (S.depth) switchTask(id); else openTask(id);
});
function showToast(arr) {
  // Only when paired and online. A banner still on screen adds its tasks, so the count stays true.
  if (!S.paired || S.list !== "ok") return;
  const all = NxTerm.arrivals(toast.on() ? S.shown : [], arr, S.depth > 0 ? S.cur : null);
  if (!all.length) return;
  S.shown = all;
  const t = all[0], many = all.length > 1, ids = all.map((x) => x.id).join(", ");
  $("#toast-t").textContent = many ? `${all.length} tasks need you` : `${t.id} needs you`;
  $("#toast-d").textContent = many ? ids : t.title;
  $("#toast-live").textContent = many ? `${all.length} tasks need you: ${ids}` : `${t.id} needs you: ${t.title}`;
  // List: at the bottom, at the top only when the announced row is down there. Task and file: under the nav row.
  let at = S.depth === 0 ? "bottom" : "nav";
  const li = rows[t.id];
  if (S.depth === 0 && li && li.offsetParent) {
    // Use the row's final place: a FLIP move may still hold it at its old place.
    const r = li.getBoundingClientRect(), s = scr.getBoundingClientRect();
    const f = /translateY\((-?[\d.]+)px\)/.exec(li.style.transform);
    if (r.top - s.top - (f ? +f[1] : 0) + r.height > s.height - 170) at = "top";
  }
  $("#toast").dataset.id = t.id;
  toast.show(at);
}

/* ---------- task view ---------- */
const term = $("#term"), linesEl = $("#lines"), ta = $("#reply"), sendB = $("#send"), chipsEl = $("#chips");
const fol = NxMotion.follower({
  term, pane: $("#pane-term"), pill: $("#pill"), num: $("#pill-n"),
  // No pill over Files, or over any line of a question card (options, with or without a footer).
  covers: () => S.tab !== "term" || cardUnderPill(),
});
function cardUnderPill() {
  if (!pane.q) return false;
  if (NxTerm.questionLast(S.cur.term, pane.q)) return true; // last block: hidden even when offscreen
  const b = $("#pill").getBoundingClientRect(), t = term.getBoundingClientRect();
  return [...linesEl.querySelectorAll(".ln-q")].some((e) => {
    const r = e.getBoundingClientRect();
    return r.bottom > Math.max(b.top - 4, t.top) && r.top < Math.min(b.bottom + 4, t.bottom);
  });
}
window.addEventListener("resize", () => fol.sync());
const metaKey = (t) => [t.state, t.label, t.title, t.stage, t.project].join("\u0001");
function fillMeta() {
  const t = S.cur, m = $("#t-meta");
  $("#t-title").textContent = $("#f-title").textContent = t.title;
  m.replaceChildren(t.state === "needs" ? waitEl("Waiting") : stateEl(t), h("span", "tid", t.id),
    h("span", "stage", t.stage), projEl(t));
  if (m._k && m._k !== t.state) anim(m.firstElementChild, "pop");
  m._k = t.state; t._k = metaKey(t);
  if ($(".age", m)) $(".age", m).textContent = age(t);
}
function setTab(k) {
  S.tab = k;
  $$("[data-seg]").forEach((b) => {
    b.setAttribute("aria-selected", String(b.dataset.seg === k));
    b.tabIndex = b.dataset.seg === k ? 0 : -1;
  });
  $("#ind").dataset.at = k;
  $$(".pane").forEach((p) => { p.dataset.on = String(p.dataset.pane === k); });
  fol.sync();
}
const pane = NxTerm.pane({
  term, lines: linesEl, chipsEl, fol, fx: NxMotion, task: () => S.cur, sent: () => S.justSent,
  others: () => needsList().filter((x) => x !== S.cur).length,
});
const refresh = pane.refresh;
async function loadScreen() {
  const t = S.cur;
  if (!t || t.busy || S.depth < 1 || !S.paired) return;
  const ep = S.ep;
  t.busy = true; const r = await api(`/tasks/${enc(t.id)}/screen`); t.busy = false;
  if (S.cur !== t || ep !== S.ep) return;
  if (r.status === 401) return unauth();
  if (down(r)) { setConn("retry"); return; }
  if (S.conn === "retry" && S.list === "ok") setConn("ok");
  S.noShell = r.status === 404;
  if (S.noShell) { S.capAt = Date.now(); if (t.term.length) pane.rebuild([]); return; }
  if (!r.ok || !r.j || typeof r.j.text !== "string") return;
  S.capAt = Date.now();
  blip("#dot-t");
  const next = NxTerm.screenLines(r.j.text), m = NxTerm.merge(t.term, next);
  if (m.mode === "append") pane.append(m.added); else if (m.mode === "rebuild") pane.rebuild(next);
}
setInterval(() => { if (!document.hidden) loadScreen(); }, 3000);
const renderFiles = (t) => $("#files").replaceChildren(...fileRows(t.files));
async function loadFiles(t) {
  const r = await api(`/tasks/${enc(t.id)}`);
  if (r.status === 401) return unauth();
  if (!r.ok || !r.j) return;
  t.files = Array.isArray(r.j.files) ? r.j.files : [];
  if (S.cur === t) renderFiles(t);
}
const pressChips = () => $$("[data-q]", chipsEl)
  .forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.q === ta.value)));
chipsEl.addEventListener("click", (e) => {
  const nx = e.target.closest("[data-next]"), b = e.target.closest("[data-q]");
  if (nx) { const n = needsList().find((x) => x !== S.cur); if (n) switchTask(n.id); return; }
  if (!b || sendB.dataset.state !== "idle") return;
  ta.value = b.dataset.q;
  counter(); pressChips();
  $("#composer").removeAttribute("data-err");
  $("#note").textContent = `Send answers ${b.dataset.q}`;
  // Focus Send, not the field: no keyboard pops up over the terminal.
  sendB.focus({ preventScroll: true });
});
// Header and composer float over the terminal; keep its padding in step with their height.
const dock = new ResizeObserver(() => {
  const v = view("task");
  v.style.setProperty("--hh", $("#th").offsetHeight + "px");
  v.style.setProperty("--ch", $("#composer").offsetHeight + "px");
  // When the dock grows (chips, hint, a longer reply) the end of the terminal stays in view.
  if (fol.follow && S.depth >= 1) fol.end(true);
  fol.sync(); // the pill moved with --ch: it must not sit over a question line
});
dock.observe($("#th"));
dock.observe($("#composer"));
function fillTask(t) {
  Object.assign(S, { cur: t, justSent: false, noShell: false, capAt: Date.now() });
  $("#f-id").textContent = $("#back-file-l").textContent = t.id;
  $("#t-meta")._k = t.state; fillMeta();
  fol.reset(); pane.show(t); renderFiles(t);
  S.sub = (S.sub || 0) + 1; // a reply still on its way belongs to the old open
  ta.readOnly = false;
  ta.value = ""; counter(); setSend("idle");
  requestAnimationFrame(() => { fol.end(true); fol.fades(); });
  loadScreen(); loadFiles(t);
}

/* ---------- open and close: the row grows into the task page; with no row on screen the page rises ---------- */
const mo = $("#morph"), boxOf = (li) => (S.list === "ok" ? NxMotion.rowBox(li, scr) : null);
function openTask(id, li) {
  const t = byMap.get(id), v = view("task"), row = li || rows[id];
  if (!t) return;
  const b = M() && S.depth === 0 && S.paired ? boxOf(row) : null;
  quiet([$("#panes"), $(".seg"), v], () => {
    setTab("term");
    fillTask(t);
    v.classList.remove("mo-in", "mo-out");
    S.hide = b ? "off" : "sink";
    layout();
  });
  // The reply field is not focused: the iOS keyboard would cover the terminal.
  if (b) NxMotion.grow(mo, row, b, v);
  S.paired = true;
  S.depth = 1;
  layout();
  loadScreen(); // fillTask ran at depth 0, where the screen is not loaded
}
function closeTask() {
  const v = view("task"), li = S.cur && rows[S.cur.id], lv = view("list");
  let b = null;
  // Measure the row where it will be once the list is back at full size.
  if (M() && li) quiet([lv], () => { lv.dataset.pos = "front"; b = boxOf(li); lv.dataset.pos = "under"; });
  S.hide = b ? "off" : "sink";
  if (b) NxMotion.shrink(mo, li, b, v);
  S.depth = 0;
  layout();
}
function switchTask(id) {
  const t = byMap.get(id), parts = [$("#th-body"), $("#panes")];
  if (!t) return;
  if (!M()) { setTab("term"); fillTask(t); return; }
  parts.forEach((p) => anim(p, "swap-out"));
  later(() => {
    quiet([$("#panes"), $(".seg")], () => setTab("term"));
    fillTask(t);
    parts.forEach((p) => { p.classList.remove("swap-out"); anim(p, "swap-in"); });
  }, 160);
}
async function openFile(n) {
  const t = S.cur;
  $("#f-name").textContent = $("#f-name-s").textContent = n;
  $("#doc").textContent = "Loading...";
  $("#file-scroll").scrollTop = 0;
  foldFile();
  S.depth = 2;
  layout();
  const r = await api(`/tasks/${enc(t.id)}/files/${enc(n)}`);
  if (S.cur !== t || $("#f-name").textContent !== n) return;
  if (r.status === 401) return unauth();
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
/* ---------- reply ---------- */
// Safari has no field-sizing: grow by hand, capped at 120 px.
function counter() {
  if (!CSS.supports("field-sizing", "content")) {
    ta.style.height = "auto"; ta.style.height = Math.min(120, ta.scrollHeight) + "px";
  }
  $("#cnt").textContent = `${ta.value.length}/4000`;
  if (sendB.dataset.state === "idle") sendB.disabled = ta.value.trim() === "";
}
const NOTE = () => (fine.matches ? "Enter sends, Shift+Enter adds a line" : "Pasted into the terminal, then Enter");
function setSend(s, msg) {
  sendB.dataset.state = s;
  $("#composer").toggleAttribute("data-busy", s !== "idle");
  // An error stays on screen, whatever has focus, until the next edit or send.
  $("#composer").toggleAttribute("data-err", s === "idle" && !!msg);
  sendB.disabled = s !== "idle" || ta.value.trim() === "";
  $("#note").textContent = msg || (s === "sent" ? "Sent to the terminal" : s === "sending" ? "Sending" : NOTE());
}
ta.addEventListener("input", () => {
  counter(); pressChips();
  if (sendB.dataset.state === "idle") { $("#composer").removeAttribute("data-err"); $("#note").textContent = NOTE(); }
});
// On touch, Return adds a line and only the Send button sends.
ta.addEventListener("keydown", (e) => {
  if (e.key !== "Enter" || e.shiftKey || e.isComposing || !fine.matches) return;
  e.preventDefault();
  $("#composer").requestSubmit();
});
const REPLY_ERR = { 409: "No agent is running in this task", 400: "The reply was not accepted" };
$("#composer").addEventListener("submit", async (e) => {
  e.preventDefault();
  const txt = ta.value.trim();
  if (!txt || sendB.dataset.state !== "idle") return;
  setSend("sending");
  ta.readOnly = true;
  const t = S.cur, sub = S.sub, r = await api(`/tasks/${enc(t.id)}/reply`, { text: txt });
  if (r.status === 401) { ta.readOnly = false; setSend("idle"); return unauth(); }
  // Another open reset the composer already; this answer must not touch it.
  if (S.cur !== t || S.sub !== sub) return;
  ta.readOnly = false;
  if (!r.ok) {
    setSend("idle", down(r) ? "Could not reach your Mac, try again" : REPLY_ERR[r.status] || REPLY_ERR[400]);
    if (down(r)) setConn("retry");
    return;
  }
  ta.value = ""; setSend("sent"); counter();
  if (t.state === "needs") {
    Object.assign(t, { state: "working", label: "Working", hold: Date.now() + 8000 });
    fillMeta(); renderList();
  }
  S.justSent = true; refresh();
  later(() => { if (sendB.dataset.state === "sent") setSend("idle"); }, 1100);
  setTimeout(loadScreen, 700); // the Mac echoes the answer; pick it up before the next poll
});
/* ---------- pairing ---------- */
const HINT = "10 letters and digits, no look-alikes", code = $("#code"), otp = $("#otp");
const pairUi = NxMotion.slots(code, otp, $("#pair-btn"), $("#code-h"), HINT);
let pairing = false;
const PAIR_ERR = (r) => (r.status === 429 ? "Pairing is closed for 60 s. Run natamux mobile pair for a new code."
  : r.status === 400 ? "That code is not right. Check it and try again."
    : down(r) ? "Can't reach your Mac. Check the VPN and try again." : "Pairing failed. Try again.");
$("#pair-form").addEventListener("submit", async (e) => {
  e.preventDefault();
  const v = code.value.trim().toUpperCase();
  if (pairing) return;
  if (v.length < 10) { pairUi.hint("Enter all 10 characters of the code", true); return; }
  pairing = true;
  pairUi.label(ic("spin", "loop-spin"), "Pairing");
  const r = await api("/pair", { code: v, name: $("#dev").value.trim().slice(0, 40) || "My phone" });
  if (!r.ok) { pairing = false; pairUi.label(null, "Pair"); pairUi.hint(PAIR_ERR(r), true); return; }
  pairUi.label(ic("tick"), "Paired"); anim($("#hero"), "done");
  later(() => {
    Object.assign(S, { paired: true, depth: 0, everOk: false });
    setList("loading");
    layout();
    pairing = false;
    pollList();
  }, 500);
});
function showPairing() {
  Object.assign(S, { paired: false, depth: 0, hide: "sink", everOk: false, cur: null });
  pairing = false;
  byMap.clear(); T = []; list.clear(); code.value = "";
  pairUi.paint(false); pairUi.hint(HINT, false); pairUi.label(null, "Pair");
  layout();
}
$("#to-pair").addEventListener("click", showPairing);
/* ---------- sign out ---------- */
const shNote = $("#sh-note"), SH_NOTE = shNote.textContent;
const sheet = NxMotion.sheet($("#scrim"), $("#sh-no"), $("#sh-yes"), async () => {
  const r = await api("/logout", {});
  // Only a confirmed logout or a 401 ends the session; else the cookie may still work.
  if (r.ok || r.status === 401) { later(showPairing, 160); return; }
  const why = down(r) ? "The Mac cannot be reached. You are still signed in." : "Sign out failed.";
  shNote.textContent = why + " Try again."; sheet.open();
});
$("#logout").addEventListener("click", () => { shNote.textContent = SH_NOTE; sheet.open(); });
/* ---------- start ---------- */
layout(); pairUi.paint(false); setSend("idle"); setList("loading");
requestAnimationFrame(() => requestAnimationFrame(() => scr.classList.remove("boot")));
pollList();
})();
