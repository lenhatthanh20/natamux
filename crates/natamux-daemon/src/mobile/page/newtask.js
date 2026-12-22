"use strict";
// The New task sheet: the fields of the desktop Start a task dialog, grouped for a phone. The rules
// are in newtask-rules.js, the reads in newtask-data.js. Server text only goes through textContent.
(() => {
const $ = (s) => document.querySelector(s);
const R = NxNewRules, { h, ic } = NxTerm;
const HUES = [12, 38, 62, 90, 130, 160, 185, 205, 228, 255, 282, 312, 340];
const MAX_LABELS = 10, SHOWN_LABELS = 12;
const DOWN = "Can't reach your Mac. Your task was not started.";
const fresh = () => ({
  title: "", labels: [], labelText: "", ctx: "manual", notes: "", reference: "", skill: "", files: [], refused: [], repo: "",
  noWorktree: false, base: "", branch: "", branchEdited: false, agent: null, singleAgent: false, model: "",
});
// Under reduced motion --m is 0 (motion.js), so a JS scroll jumps too.
const smooth = () => (+getComputedStyle(document.documentElement).getPropertyValue("--m") ? "smooth" : "auto");
const hue = (name) => HUES[[...name].reduce((a, c) => (a * 31 + c.codePointAt(0)) >>> 0, 7) % HUES.length];

// d: { api, down, unauth, made(task, toastText) }.
function setup(d) {
  const scr = $("#screen"), sheet = $("#nt"), plus = $("#t-new");
  let s = fresh(), data = null, loading = false, busy = false, isOpen = false, err = null, seq = 0;
  const dl = NxNewData.loader({ api: d.api, unauth: () => { close(); d.unauth(); }, changed: () => render() });

  /* ---------- what the form shows ---------- */
  const repos = () => (data ? data.repos : []);
  const repo = () => repos().find((r) => r.id === s.repo) || null;
  const proj = () => (repo() ? dl.project(repo().id) : {});
  function choices() {
    const p = proj(), sources = p.settings && p.settings.context ? p.settings.context.sources : null;
    return R.sourceChoices(sources, !!(p.skills && p.skills.length));
  }
  const choice = () => R.pickSource(choices(), s.ctx);
  const agentOf = () => (data && s.agent ? data.agents.find((a) => a.id === s.agent) : null);
  const takesModel = () => !!(agentOf() && agentOf().model);
  const pattern = () => { const st = proj().settings; return st && st.git ? st.git.branchName || null : null; };
  const form = () => ({ ...s, labels: R.addLabel(s.labels, s.labelText, MAX_LABELS), agent: s.agent || "", model: takesModel() ? s.model : "" });
  function reason() {
    if (!data) return loading ? "Loading your projects" : "Could not read your projects";
    if (!repos().length) return "Add a project on the Mac first";
    return R.blockedReason(form(), choice(), repo() ? repo().trusted : undefined);
  }
  const dirty = () => !!(s.title || s.notes || s.reference || s.files.length || s.labels.length || s.labelText.trim() || s.branchEdited
    || s.model || s.skill);

  /* ---------- render: state to the DOM ---------- */
  const setVal = (el, v) => { if (el.value !== v) el.value = v; };
  // A select gets new options only when they changed, so an open picker is not reset by a poll.
  function fill(sel, opts, value) {
    const key = JSON.stringify(opts);
    if (sel._k !== key) {
      sel._k = key;
      sel.replaceChildren(...opts.map((o) => {
        if (o.group) {
          const g = document.createElement("optgroup"); g.label = o.group;
          g.append(...o.items.map((x) => option(x.v, x.t)));
          return g;
        }
        return option(o.v, o.t);
      }));
    }
    setVal(sel, value);
    const at = sel.options[sel.selectedIndex];
    return at ? at.textContent : "";
  }
  function option(v, t) { const o = document.createElement("option"); o.value = v; o.textContent = t; return o; }
  function chip(name, x, label) {
    const c = h("span", "nt-chip", "");
    c.style.setProperty("--h", hue(name));
    c.append(h("span", "", name));
    const b = h("button", "nt-chip-x", ""); b.type = "button"; b.setAttribute("aria-label", label); b.append(ic("x"));
    b.addEventListener("click", x);
    c.append(b);
    return c;
  }
  function renderLabels() {
    const known = ((data && data.labels) || []).filter((n) => !s.labels.includes(n)).slice(0, SHOWN_LABELS);
    const full = s.labels.length >= MAX_LABELS;
    const picked = s.labels.map((n) => chip(n, () => { s.labels = s.labels.filter((x) => x !== n); render(); }, `Remove label ${n}`));
    const picks = full ? [] : known.map((n) => {
      const b = h("button", "nt-chip pick", `+ ${n}`); b.type = "button"; b.style.setProperty("--h", hue(n));
      b.addEventListener("click", () => { s.labels.push(n); render(); });
      return b;
    });
    $("#nt-labels").replaceChildren(...picked, ...picks);
    $("#nt-labels-cell").hidden = !picked.length && !picks.length;
    setVal($("#nt-label"), s.labelText);
    $("#nt-label").disabled = busy || full;
    $("#nt-label").placeholder = full ? `At most ${MAX_LABELS} labels` : "Add a label";
  }
  function renderFiles() {
    const box = $("#nt-files-list"), list = h("div", "nt-chips", "");
    list.append(...s.files.map((f) => {
      const c = chip(f.name, () => { s.files = s.files.filter((g) => g !== f); s.refused = []; render(); }, `Remove ${f.name}`);
      c.classList.add("file"); c.firstChild.after(h("em", "", R.formatBytes(f.size)));
      return c;
    }));
    const why = s.refused.map((t) => { const p = h("p", "nt-refuse", ""); p.append(ic("warn"), h("span", "", t)); return p; });
    box.replaceChildren(...(s.files.length ? [list] : []), ...why);
    box.hidden = !s.files.length && !why.length;
    const n = s.files.length;
    $("#nt-files-n").textContent = n ? `${n} ${n > 1 ? "files" : "file"}` : "None";
  }
  function renderContext() {
    const c = choice(), notes = c.kind === "manual", p = proj();
    $("#nt-ctx-v").textContent = R.sourceLabel(c);
    $("#nt-notes-cell").hidden = !notes; $("#nt-ref-cell").hidden = notes; $("#nt-skill-cell").hidden = !c.agentSkill;
    $("#nt-ref").placeholder = R.refHint(c, s.skill) || "Reference";
    $("#nt-ctx-f").textContent = R.contextHint(c, s.skill);
    $("#nt-ncnt").hidden = s.notes.length < 18000; $("#nt-ncnt").textContent = `${s.notes.length} / ${R.MAX_NOTES}`;
    const skills = (p.skills || []).map((k) => ({ v: k.name, t: k.name }));
    $("#nt-skill-v").textContent = fill($("#nt-skill"), [{ v: "", t: "Pick a skill" }, ...skills], s.skill);
  }
  function renderWorkspace() {
    const r = repo(), p = proj(), list = p.branches || null, start = R.startBranch(list);
    $("#nt-proj-cell").hidden = repos().length <= 1;
    $("#nt-proj-v").textContent = fill($("#nt-proj"),
      repos().map((x) => ({ v: x.id, t: x.trusted ? x.name : `${x.name} (not approved)` })), s.repo);
    $("#nt-trust-f").hidden = !r || r.trusted !== false;
    $("#nt-wt").setAttribute("aria-checked", String(!s.noWorktree));
    $("#nt-base-cell").hidden = $("#nt-branch-cell").hidden = s.noWorktree;
    const local = ((list && list.branches) || []).filter((b) => b !== start).map((b) => ({ v: b, t: b }));
    const remote = (p.remote || []).map((b) => ({ v: b, t: b }));
    const opts = [{ v: "", t: start ? `${start} (default)` : "Default branch" }, ...local];
    if (remote.length) opts.push({ group: "origin", items: remote });
    if (s.base && ![...local, ...remote].some((o) => o.v === s.base)) s.base = "";
    $("#nt-base-v").textContent = fill($("#nt-base"), opts, s.base);
    const pre = R.prefillBranch(pattern(), r ? r.name : "", s.title);
    if (!s.branchEdited) s.branch = pre || "";
    setVal($("#nt-branch"), s.branch);
    $("#nt-branch").placeholder = R.branchPattern(pattern());
    $("#nt-follow").hidden = !s.branchEdited;
    $("#nt-wt-f").textContent = s.noWorktree ? "Runs in the project folder itself: no worktree, no new branch."
      : "The agent works on its own branch in a new folder. With a task id at the start of the title, the branch"
        + " name follows the title until you edit it.";
  }
  function renderAgent() {
    const agents = data ? data.agents : [];
    const opts = [...agents.map((a) => ({ v: a.id, t: a.name })), { v: "", t: "No agent, a plain terminal" }];
    $("#nt-agent-v").textContent = fill($("#nt-agent"), opts, s.agent || "");
    $("#nt-flow").querySelectorAll("[data-v]").forEach((b) => {
      b.setAttribute("aria-checked", String((b.dataset.v === "one") === s.singleAgent));
    });
    const none = !s.agent, m = takesModel();
    $("#nt-flow-f").textContent = !s.singleAgent ? "Full flow runs every stage of the project."
      : none ? "One agent needs an agent. Pick one above." : "One agent runs a single agent and nothing else.";
    $("#nt-flow-f").classList.toggle("bad", s.singleAgent && none);
    $("#nt-model-cell").hidden = $("#nt-model-f").hidden = !m;
    const a = agentOf(); $("#nt-model").placeholder = R.modelHint(a ? a.base : "");
  }
  function render() {
    setVal($("#nt-title"), s.title); setVal($("#nt-notes"), s.notes); setVal($("#nt-ref"), s.reference);
    setVal($("#nt-model"), s.model);
    const titled = s.title.trim().length;
    $("#nt-tcnt").textContent = titled > 340 ? `${titled} / ${R.MAX_TITLE}` : "";
    $("#nt-tcnt").parentElement.classList.toggle("bad", titled > R.MAX_TITLE);
    renderLabels(); renderContext(); renderFiles(); renderWorkspace(); renderAgent();
    const why = reason(), can = !why && !busy;
    $("#nt-go").disabled = $("#nt-go-top").disabled = !can;
    $("#nt-go").setAttribute("aria-busy", String(busy));
    $("#nt-go-l").replaceChildren(...(busy ? [ic("spin", "loop-spin"), " "] : []), R.startLabel(busy));
    $("#nt-reason").textContent = busy ? "" : why || "";
    $("#nt-cancel").disabled = busy;
    sheet.querySelectorAll("input,textarea,select,.nt-sw,.nt-seg button,.nt-chip-x,.nt-chip.pick,.nt-reset,#nt-ctx")
      .forEach((e) => { if (e.id !== "nt-label") e.disabled = busy; });
    $("#nt-banner").hidden = !err;
    if (err) $("#nt-banner-m").textContent = err;
  }

  /* ---------- open and close ---------- */
  async function load() {
    const my = ++seq;
    data = null; loading = true; dl.reset(); render();
    const j = await dl.form();
    if (my !== seq || !isOpen) return;
    loading = false; data = j;
    if (j) {
      if (!j.repos.some((r) => r.id === s.repo)) s.repo = j.repos.length ? j.repos[0].id : "";
      if (s.agent === null) s.agent = j.agents.some((a) => a.id === j.defaultAgent) ? j.defaultAgent : "";
    }
    render();
  }
  function open() {
    if (isOpen) return;
    isOpen = true; err = null; sheet.inert = false; sheet.style.transform = "";
    scr.dataset.nt = "open"; plus.setAttribute("aria-expanded", "true");
    // No focus: the keyboard comes only on a tap.
    load();
  }
  function close() {
    isOpen = false; seq++; sheet.inert = true; sheet.style.transform = "";
    delete scr.dataset.nt; plus.setAttribute("aria-expanded", "false");
    if (sheet.contains(document.activeElement)) document.activeElement.blur();
  }
  const discard = () => { s = fresh(); err = null; close(); };
  // Esc first, so an open action sheet takes its own Escape (registered after this one).
  // Stop the event once handled: requestClose may open the Discard sheet, whose own
  // Escape handler would otherwise close it in the same key press.
  addEventListener("keydown", (e) => {
    if (e.key !== "Escape" || !isOpen || document.querySelector(".scrim[data-on=true]")) return;
    requestClose();
    e.stopImmediatePropagation();
  });
  const dis = NxMotion.sheet($("#nt-dis-scrim"), $("#nt-dis-no"), $("#nt-dis-yes"), discard);
  // An untouched form closes at once; a touched one asks first.
  function requestClose() {
    if (busy) return;
    if (!dirty()) { discard(); return; }
    sheet.style.transform = "";
    dis.open();
  }
  sheet.inert = true;
  plus.addEventListener("click", () => (isOpen ? requestClose() : open()));
  $("#nt-cancel").addEventListener("click", requestClose);
  $("#nt-scrim").addEventListener("click", requestClose);

  /* ---------- Context from: an action sheet ---------- */
  const ctxScrim = $("#nt-ctx-scrim");
  const ctxClose = () => { ctxScrim.dataset.on = "false"; };
  $("#nt-ctx").addEventListener("click", () => {
    const now = choice();
    $("#nt-ctx-list").replaceChildren(...choices().map((c) => {
      const b = h("button", "sh-btn sh-go", ""); b.type = "button";
      b.setAttribute("aria-checked", String(c.key === now.key)); b.setAttribute("role", "menuitemradio");
      if (c.key === now.key) b.append(ic("tick"), " ");
      b.append(R.sourceLabel(c));
      b.addEventListener("click", () => { s.ctx = c.key; if (!c.agentSkill) s.skill = ""; ctxClose(); render(); });
      return b;
    }));
    ctxScrim.dataset.on = "true";
    setTimeout(() => $("#nt-ctx-no").focus(), 60);
  });
  $("#nt-ctx-no").addEventListener("click", ctxClose);
  ctxScrim.addEventListener("click", (e) => { if (e.target === ctxScrim) ctxClose(); });
  addEventListener("keydown", (e) => { if (e.key === "Escape" && ctxScrim.dataset.on === "true") ctxClose(); });

  /* ---------- fields ---------- */
  const on = (id, ev, fn) => $(id).addEventListener(ev, fn);
  on("#nt-title", "input", (e) => { s.title = e.target.value; render(); });
  on("#nt-notes", "input", (e) => { s.notes = e.target.value; render(); });
  on("#nt-ref", "input", (e) => { s.reference = e.target.value; render(); });
  on("#nt-model", "input", (e) => { s.model = e.target.value; render(); });
  on("#nt-skill", "change", (e) => { s.skill = e.target.value; render(); });
  on("#nt-proj", "change", (e) => { s.repo = e.target.value; s.base = ""; err = null; render(); });
  on("#nt-base", "change", (e) => { s.base = e.target.value; render(); });
  on("#nt-agent", "change", (e) => { s.agent = e.target.value; render(); });
  on("#nt-wt", "click", () => { s.noWorktree = !s.noWorktree; render(); });
  on("#nt-branch", "input", (e) => {
    const r = repo();
    s.branch = e.target.value;
    s.branchEdited = s.branch !== (R.prefillBranch(pattern(), r ? r.name : "", s.title) || "");
    render();
  });
  on("#nt-follow", "click", () => { s.branchEdited = false; render(); });
  on("#nt-flow", "click", (e) => {
    const b = e.target.closest("[data-v]");
    if (b && !busy) { s.singleAgent = b.dataset.v === "one"; render(); }
  });
  on("#nt-label", "keydown", (e) => {
    if (e.key !== "Enter" && e.key !== ",") return;
    e.preventDefault();
    s.labels = R.addLabel(s.labels, e.target.value, MAX_LABELS); s.labelText = ""; render();
  });
  on("#nt-label", "input", (e) => { s.labelText = e.target.value; render(); });
  on("#nt-files", "change", (e) => {
    const { kept, refused } = R.fitFiles(s.files, [...e.target.files]);
    s.files = [...s.files, ...kept]; s.refused = refused;
    e.target.value = ""; render();
  });
  // Return in a one-line field closes the keyboard; it never starts the task by accident.
  sheet.addEventListener("keydown", (e) => {
    const t = e.target;
    if (e.key === "Enter" && t.tagName === "INPUT" && t.type === "text" && t.id !== "nt-label") { e.preventDefault(); t.blur(); }
  });

  /* ---------- the keyboard: the sheet ends above it, the field scrolls into view ---------- */
  const vv = window.visualViewport;
  function keyboard() {
    const kb = vv ? Math.max(0, innerHeight - vv.height - vv.offsetTop) : 0;
    sheet.style.setProperty("--kb", kb + "px");
    sheet.classList.toggle("kb", kb > 80);
  }
  if (vv) { vv.addEventListener("resize", keyboard); vv.addEventListener("scroll", keyboard); }
  sheet.addEventListener("focusin", (e) => {
    const t = e.target;
    if (!/INPUT|TEXTAREA/.test(t.tagName) || t.type === "file") return;
    setTimeout(() => { if (document.activeElement === t) t.scrollIntoView({ block: "center", behavior: smooth() }); }, 260);
  });

  /* ---------- drag the handle or header down to close ---------- */
  (() => {
    const top = $("#nt-top");
    let y0 = null, dy = 0;
    top.addEventListener("pointerdown", (e) => {
      if (e.target.closest("button") || busy) return;
      y0 = e.clientY; dy = 0; top.setPointerCapture(e.pointerId); sheet.classList.add("dragging");
    });
    top.addEventListener("pointermove", (e) => {
      if (y0 === null) return;
      dy = Math.max(0, e.clientY - y0); sheet.style.transform = `translateY(${dy}px)`;
    });
    const up = () => {
      if (y0 === null) return;
      y0 = null; sheet.classList.remove("dragging");
      if (dy > 110) requestClose(); else sheet.style.transform = "";
    };
    top.addEventListener("pointerup", up); top.addEventListener("pointercancel", up);
  })();

  /* ---------- Start ---------- */
  const readFile = (f) => new Promise((ok, bad) => {
    const r = new FileReader();
    r.onload = () => ok({ name: f.name, data: String(r.result).split(",")[1] || "" });
    r.onerror = () => bad(r.error);
    r.readAsDataURL(f);
  });
  function fail(msg) {
    err = msg; render();
    NxMotion.anim($("#nt-banner"), "shake");
    $("#nt-body").scrollTo({ top: 0, behavior: smooth() });
  }
  sheet.addEventListener("submit", async (e) => {
    e.preventDefault();
    if (busy || reason()) return; // one request at a time
    busy = true; err = null; render();
    const my = seq;
    let files;
    try { files = await Promise.all(s.files.map(readFile)); } catch {
      busy = false; fail("A file could not be read. Pick it again."); return;
    }
    const body = R.newWorkspaceBody(form(), choice(), files);
    // Files go base64 inside the JSON, so a big upload gets more time than a read.
    const r = await d.api("/workspaces", body, files.length ? 120000 : 20000);
    busy = false;
    if (my !== seq) return;
    if (r.status === 401) { close(); d.unauth(); return; }
    if (r.status === 202 && r.j && r.j.task) {
      const text = R.madeToast(r.j.task.id, body.worktree);
      discard(); d.made(r.j.task, text);
      return;
    }
    if (r.j && r.j.error === "untrusted" && repo()) repo().trusted = false;
    fail(d.down(r) ? DOWN : (r.j && r.j.message) || "That did not work. Try again.");
  });

  render();
  return { open, close, isOpen: () => isOpen };
}

window.NxNewTask = { setup };
})();
