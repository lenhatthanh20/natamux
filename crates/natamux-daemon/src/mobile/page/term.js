"use strict";
// Pure functions for the terminal text of a task: no DOM, so Node tests can load this file too.
// The question, the chips and the merge work on the plain text of the lines; runs.js draws them.
(() => {
const R = typeof module !== "undefined" ? require("./runs.js") : window.NxRuns;
const BOX = /[│╭╮╰╯─]/g;
// Claude Code marks the cursor row with ❯, Codex with ›.
const OPTION = /^\s*(?:[❯›]\s*)?(\d)[.)]\s+(.+)$/;
const YES_NO = /\(y\/n\)|\(yes\/no\)|\[y\/n\]/i;
const WINDOW = 12;

const unbox = (line) => line.replace(BOX, "");
const isBlank = (line) => unbox(line).trim() === "";
const askText = (line) => unbox(line).replace(/^\s*[❯›]\s*/, "").trim();
const indent = (line) => unbox(line).search(/\S|$/);
// A numbered option or a y/n prompt; a row that asks. prompt.js shares these rules.
const menuRow = (line) => OPTION.test(unbox(line).trimEnd()) || YES_NO.test(askText(line));
const askRow = (line) => askText(line).endsWith("?");

// The plain text of screen lines (runs.js `line`), for the rules below.
const texts = (lines) => lines.map((l) => l.text);
// The texts the question rules read: a task's lines without the agent's input area, the last `tail`
// rows (app.js loadScreen). The area is drawn, but its box and status rows are no question or footer.
const asks = (t) => texts(t.tail ? t.term.slice(0, Math.max(0, t.term.length - t.tail)) : t.term);

// The first row of the question that ends at row qi. Agents wrap a long reply with hard rows, so
// the rows above belong to it up to a blank row, an option, or a row indented less (its first row).
// At most 6 rows; a row ending with ".", ":" or "," does not end it.
function askStart(lines, qi) {
  const low = indent(lines[qi]);
  let qs = qi;
  while (qi - qs < 5 && qs > 0) {
    const p = lines[qs - 1];
    if (isBlank(p) || OPTION.test(unbox(p).trimEnd())) break;
    qs--;
    if (indent(p) < low) break;
  }
  return qs;
}

// The agent's last question among the last 12 non-empty lines, with the numbered options after it.
// qs..end are the lines of the card: the question rows (qs..qi) and the lines after it up to the next blank line.
function parse(lines) {
  const recent = [];
  for (let i = lines.length - 1; i >= 0 && recent.length < WINDOW; i--) if (!isBlank(lines[i])) recent.unshift(i);
  const qi = [...recent].reverse().find((i) => {
    const t = askText(lines[i]);
    return t.endsWith("?") || YES_NO.test(t);
  });
  if (qi === undefined) return null;
  let end = qi;
  while (end + 1 < lines.length && !isBlank(lines[end + 1])) end++;
  const options = [];
  for (let i = qi + 1; i < lines.length && options.length < 4; i++) {
    const m = OPTION.exec(unbox(lines[i]).trimEnd());
    if (!m) continue;
    options.push({ send: m[1], num: m[1], text: m[2].trim() });
    end = Math.max(end, i); // a blank line may sit between the question and its options
  }
  // A long option wraps onto the next grid row: the card covers it; the chip keeps the first row.
  while (end + 1 < lines.length && !isBlank(lines[end + 1]) && !OPTION.test(unbox(lines[end + 1]).trimEnd())) end++;
  // ctx: all screen text up to the menu (the screen holds at most `max` lines), so any changed line counts.
  const ctx = [];
  for (let i = end; i >= 0; i--) if (!isBlank(lines[i])) ctx.unshift(lines[i].trim());
  const qs = askStart(lines, qi), ask = lines.slice(qs, qi + 1).map(askText).join(" ");
  return { qs, qi, end, options, ctx, ask, yn: !options.length && YES_NO.test(askText(lines[qi])) };
}
// Chips for a parsed question: numbered options (label "1 · main"), or Yes and No.
function chips(q) {
  if (!q) return [];
  if (q.options.length) return q.options;
  return q.yn ? [{ send: "y", num: null, text: "Yes" }, { send: "n", num: null, text: "No" }] : [];
}

// How the new screen differs from the shown one: nothing, new lines at the end, or a redraw.
// A screen line counts by its key (text and style), so the same text in a new colour is a change.
// slid: the screen may have scrolled (a full window of `max` lines); the caller knows `max`.
function merge(old, next, slid = false) {
  const key = (x) => (x && x.key !== undefined ? x.key : x), o = old.map(key), n = next.map(key);
  if (o.length === n.length && n.every((x, i) => x === o[i])) return { mode: "same", added: [] };
  let k = 0;
  while (k < o.length && !o.slice(k).every((x, i) => x === n[i])) k++;
  const added = next.slice(old.length - k);
  // Append only when the old text is a prefix, or the `max`-line window slid; anything else is a redraw.
  const append = old.length && k < old.length && added.length && (k === 0 || slid);
  return append ? { mode: "append", added } : { mode: "rebuild", added: [] };
}

// Index of the last line with text (box borders count as empty), or -1.
function lastText(lines) {
  let i = lines.length - 1;
  while (i >= 0 && isBlank(lines[i])) i--;
  return i;
}

// True when the question card is the last block of the screen (no footer text after it).
const questionLast = (lines, q) => !!q && q.end >= lastText(lines);

// DOM builders for the terminal pane. Text only ever goes through textContent.
// The rows of the agent's question get a mark and no look of their own: the terminal reads as on
// the desktop (T-0498). The pill stays off these rows, and the chips answer them.
function markCard(els, q) {
  els.forEach((e, i) => e.classList[q && i >= q.qs && i <= q.end ? "add" : "remove"]("ln-q"));
}
// The thumb of the vertical bar in px: as tall as the part in view (at least 24 px), and at the
// track's top at scroll 0, at its bottom at the end.
function vThumb(track, see, all, top) {
  const size = Math.min(track, Math.max(24, (track * see) / all)), room = Math.max(0, all - see);
  return { size, at: room ? ((track - size) * Math.min(room, Math.max(0, top))) / room : 0 };
}
// Thin bars for the sideways pan of a wide grid (bar) and for the vertical scroll (vbar): the
// terminal hides its own scrollbars. Gives a function that sets the bars again after the grid changed.
function panBar(term, bar, vbar) {
  const sync = () => {
    const all = term.scrollWidth, see = term.clientWidth;
    bar.hidden = !(see > 0 && all > see + 1);
    if (!bar.hidden) {
      // The thumb is as wide as the part in view; a translate counts in its own width.
      bar.firstElementChild.style.width = (see / all) * 100 + "%";
      bar.firstElementChild.style.transform = `translateX(${(term.scrollLeft / see) * 100}%)`;
    }
    if (!vbar) return;
    const allH = term.scrollHeight, seeH = term.clientHeight;
    vbar.hidden = !(seeH > 0 && allH > seeH + 1);
    if (vbar.hidden) return;
    vbar.classList.toggle("up", !bar.hidden); // ends above the sideways bar
    const v = vThumb(vbar.clientHeight, seeH, allH, term.scrollTop);
    vbar.firstElementChild.style.height = v.size + "px";
    vbar.firstElementChild.style.transform = `translateY(${v.at}px)`;
  };
  term.addEventListener("scroll", sync, { passive: true });
  new ResizeObserver(sync).observe(term);
  return sync;
}
function chipEl(c) {
  const b = document.createElement("button");
  b.className = "qchip";
  b.type = "button";
  b.dataset.q = c.send;
  b.setAttribute("aria-pressed", "false");
  if (c.num) {
    const n = document.createElement("b");
    n.textContent = c.num;
    b.append(n, " · " + c.text);
  } else b.textContent = c.text;
  return b;
}

// ---- Views built from the task data. They run in the browser only; Node tests never call them. ----
const h = (tag, cls, txt) => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (txt !== undefined) e.textContent = txt;
  return e;
};
const ic = (id, cls = "") => {
  const t = document.createElement("template");
  t.innerHTML = `<svg class="ic ${cls}" aria-hidden="true"><use href="#i-${id}"/></svg>`;
  return t.content.firstChild;
};
const $ = (s, r = document) => r.querySelector(s);
const $$ = (s, r = document) => [...r.querySelectorAll(s)];
const age = (t) => {
  const s = Math.max(0, (Date.now() - t.at) / 1000);
  return s < 60 ? "now" : s < 3600 ? Math.floor(s / 60) + " m" : s < 86400 ? Math.floor(s / 3600) + " h"
    : Math.floor(s / 86400) + " d";
};
const waitWord = (t) => (t.waits === "approve" ? "Approve" : "Waiting");
const stateEl = (t) => h("span", `state st-${t.state}`, t.state === "needs" ? waitWord(t) : t.label);
const projEl = (t) => { const p = h("span", "proj"); p.append(ic("folder"), t.project || "No project"); return p; };
// One list item per stage file; a button each, or a note when there is none.
const fileRows = (files, err) => {
  const li = (c) => { const e = h("li"); e.append(c); return e; };
  return files.length ? files.map((f) => {
    const b = h("button", "frow"), i = h("span", "f-ic");
    b.type = "button";
    b.dataset.file = f.name;
    i.append(ic("file"));
    b.append(i, h("span", "fname", f.name), ic("chev", "chev"));
    return li(b);
  }) : [li(h("p", "nofiles", err ? "Could not load the files. Retrying." : "No stage files yet"))];
};
const waitEl = (word) => {
  const w = h("span", "wait");
  w.append(ic("clock"), word ? word + " " : "", h("span", "age"));
  return w;
};

// The terminal pane: lines, the question card and the answer chips. Chips only fill the reply
// field; Send sends. After a reply, a chip leads to the next waiting task.
// needs() says whether the terminal on screen waits for the user.
function pane({ term, lines, bar, vbar, chipsEl, fol, fx, task, needs, others, sent, fresh }) {
  const p = { q: null }, pan = panBar(term, bar, vbar);
  let cell = 6; // px of one grid column; app.js sets it from the font (fitFont)
  const lineNode = (x, play) => { const d = R.lineEl(x, cell); if (play) fx.anim(d, "ln-in"); return d; };
  function renderChips() {
    const t = task();
    let items = [], key = "", next = 0;
    if (needs()) {
      items = fresh() ? chips(p.q) : []; // an old screen may show an old question
      key = "o" + JSON.stringify([p.q ? p.q.ctx : "", items.map((x) => [x.send, x.text])]); // structured: no fake join
    } else if (sent() && (next = others())) key = "n" + next;
    if (chipsEl._k === key) return;
    chipsEl._k = key; chipsEl._g = (chipsEl._g || 0) + 1; // the same text on a later wait is a new generation
    chipsEl.dispatchEvent(new Event("chipschange"));
    const els = items.map(chipEl);
    if (next) {
      const b = h("button", "qchip next", `Next waiting (${next})`);
      b.type = "button";
      b.dataset.next = "1";
      b.append(ic("next"));
      els.push(b);
    }
    chipsEl.replaceChildren(...els);
    chipsEl.hidden = !els.length;
    els.forEach((b, i) => { b.style.animationDelay = i * 30 * fx.M() + "ms"; fx.anim(b, "pop"); });
  }
  p.refresh = () => {
    p.q = needs() ? parse(asks(task())) : null;
    markCard([...lines.children], p.q);
    renderChips();
    fol.sync();
    pan();
  };
  p.show = (t) => {
    lines.replaceChildren(...t.term.map((x) => lineNode(x, false)));
    chipsEl._k = null;
    p.refresh();
  };
  p.append = (arr) => {
    const t = task(), follow = fol.follow || fol.atEnd(), max = t.max || R.FALLBACK_MAX;
    arr.forEach((x) => { t.term.push(x); lines.appendChild(lineNode(x, true)); });
    while (lines.children.length > max) {
      const f = lines.firstChild, px = f.offsetHeight;
      f.remove();
      t.term.shift();
      if (!follow) term.scrollBy({ top: -px, behavior: "instant" });
    }
    p.refresh();
    if (follow) fol.end(); else fol.note(arr.length);
  };
  // A new font: the runs keep their columns, and a view that follows the end stays there.
  p.cell = (c) => {
    if (c === cell) return;
    cell = c; R.widen(lines, c); pan();
    if (fol.follow) fol.end(true);
  };
  // The screen was redrawn or edited in place: show it as it is, with no per-line motion.
  p.rebuild = (next) => {
    const follow = fol.follow || fol.atEnd(), back = follow ? null : R.keepRow(term, lines, task().term, next);
    task().term = next;
    p.show(task());
    if (follow) fol.end(true); else back();
  };
  return p;
}

// The task list: a block for Needs you, then one per project, a row per task, and the head
// (headline, status line, meter) from the same counts. Rows keep their elements between polls.
// q: the questions and the subtasks under a parent (questions.js).
function listView({ main, tasks, depth, open, fx, q }) {
  const { M, anim, roll, flip, playIn } = fx, rows = {}, secs = {};
  const pkey = (p) => "p:" + p;
  function makeSec(k, label) {
    const s = h("section", "sec" + (k === "needs" ? " sec-needs" : "")), n = h("span", "grp-n"), hd = h("h2", "sec-h");
    s.hidden = true;
    n.setAttribute("aria-hidden", "true");
    n.append(h("span", "mk"), h("span", "roll"), h("span", "grp-w"));
    hd.append(h("span", "", label), n);
    s.append(hd, h("ul", "rows"));
    main.appendChild(s);
    secs[k] = { el: s, ul: $("ul", s), cnt: $(".roll", s) };
  }
  function makeRow(t) {
    const li = h("li", "row-li"), b = h("button", "row"), top = h("span", "row-top");
    li.dataset.id = t.id;
    b.type = "button";
    top.append(h("span", "row-title"), h("span", "rt"));
    b.append(h("span", "glow"), top, h("span", "row-meta"));
    b.addEventListener("click", () => open(t.id, li));
    li.append(b);
    return li;
  }
  function setAge(li, t) {
    const a = $(".age", li), txt = age(t), had = li._a;
    if (had !== txt) { a.textContent = txt; li._a = txt; if (had) anim(a, "tick"); }
    $(".row", li).setAttribute("aria-label",
      `${t.title}, ${t.id}, ${t.stage}, ` + (t.state === "needs" ? `${waitWord(t).toLowerCase()} ${txt}${t.reason ? ", failed: " + t.reason : ""}` : t.label));
  }
  function updateRow(li, t, k) {
    const key = [t.state, t.label, t.stage, t.title, t.project, t.waits, k, t.reason].join("|"), needs = t.state === "needs";
    li._t = t;
    if (li._key !== key) {
      const rt = $(".rt", li);
      $(".row-title", li).textContent = t.title;
      // Needs-you rows show their wait age as the badge; the section already says "Needs you".
      rt.replaceChildren(needs ? waitEl(t.waits === "approve" ? "Approve" : "") : h("span", "when age"));
      $(".row-meta", li).replaceChildren(h("span", "tid", t.id), h("span", "stage", cap1(t.stage || "")),
        needs ? projEl(t) : stateEl(t), ...(needs && t.reason ? [h("span", "row-why", "Failed: " + t.reason)] : []));
      $(".row", li).dataset.s = t.state;
      if (li._key && li._key.split("|")[0] !== t.state) anim(rt.firstElementChild, "pop");
      li._key = key;
      li._a = null; li._kids = null;
    }
    q.kids(li, t);
    setAge(li, t);
  }
  // The head sentence, its status line, the nav title and the meter, all from the same counts.
  function hero() {
    const T = tasks(), wait = T.filter((t) => t.state === "needs").length, n = wait + q.extra();
    const work = T.filter((t) => t.state === "working").length, idle = T.length - wait - work;
    const w = n ? (n === 1 ? "needs you" : "need you") : "Nothing needs you";
    roll($("#roll-needs"), n);
    $("#roll-needs").hidden = !n;
    if ($("#hl-w").textContent !== w) $("#hl-w").textContent = w;
    $("#hl").setAttribute("aria-label", n ? `${n} ${w}` : w);
    $("#nav-t").textContent = n ? `${n} ${w}` : "Tasks";
    $("#list-sum").textContent = `${work} working, ${idle} idle`;
    const segs = { needs: wait, work, idle }, all = T.length || 1;
    let x = 0;
    $$(".m-seg").forEach((e) => {
      const f = segs[e.dataset.k] / all;
      e.style.transform = `translateX(${x * 100}%) scaleX(${f})`;
      x += f;
    });
    $("#meter").setAttribute("aria-label", `${n} need you, ${work} working, ${idle} idle`);
  }
  function render(first) {
    const T = tasks().filter((t) => !q.nested(t)), shown = main.offsetParent !== null && depth() === 0, before = new Map();
    if (shown) $$(".row-li").forEach((li) => {
      if (li.offsetParent) before.set(li.dataset.id, li.getBoundingClientRect().top);
    });
    const projects = [...new Set(T.map((t) => t.project))].sort((a, b) => a.localeCompare(b));
    const needs = T.filter((t) => t.state === "needs").sort(newest), want = { needs };
    if (!secs.needs) makeSec("needs", "Needs you");
    projects.forEach((p) => {
      if (!secs[pkey(p)]) makeSec(pkey(p), p || "No project");
      want[pkey(p)] = T.filter((t) => t.project === p && t.state !== "needs").sort(newest);
    });
    // Project groups stay in name order after the Needs-you block; nodes move only when the order changed.
    ["needs", ...projects.map(pkey)].forEach((k, i) => {
      if (main.children[i] !== secs[k].el) main.insertBefore(secs[k].el, main.children[i] || null);
    });
    const fresh = [];
    for (const k in secs) {
      const s = secs[k], arr = want[k] || [], was = s.el.hidden;
      s.el.hidden = !arr.length;
      if (was && arr.length && !first && shown) anim(s.el, "enter");
      arr.forEach((t, i) => {
        if (!rows[t.id]) { rows[t.id] = makeRow(t); fresh.push(rows[t.id]); }
        const li = rows[t.id];
        if (s.ul.children[i] !== li) s.ul.insertBefore(li, s.ul.children[i] || null);
        if (li._sec && li._sec !== k && k === "needs" && shown) anim($(".glow", li), "go");
        li._sec = k;
        updateRow(li, t, k);
      });
      // Header: needs-you count; for a project the working count, or the idle count when nothing works.
      const work = arr.filter((t) => t.state === "working").length;
      const n = k === "needs" ? arr.length : work || arr.length;
      const w = k === "needs" ? "waiting" : work ? "working" : "idle";
      if (arr.length) {
        roll(s.cnt, n);
        if ($(".grp-w", s.el).textContent !== w) $(".grp-w", s.el).textContent = w;
      }
      $(".mk", s.el).className = "mk mk-" + (k === "needs" ? "needs" : work ? "working" : "idle");
      $(".sec-h", s.el).setAttribute("aria-label", `${$("span", s.el).textContent}, ${n} ${w}`);
    }
    const live = new Set(T.map((t) => t.id));
    for (const id in rows) if (!live.has(id)) { rows[id].remove(); delete rows[id]; }
    hero();
    if (shown && M()) $$(".row-li").forEach((li) => {
      const b0 = before.get(li.dataset.id), dy = b0 == null ? 0 : b0 - li.getBoundingClientRect().top;
      if (Math.abs(dy) >= 2) flip(li, dy);
    });
    // First load staggers every row; a later poll plays the entrance for the new rows only.
    if (first) playIn($$(".row-li"));
    else if (shown) playIn(fresh);
  }
  const tick = () => {
    q.tick();
    for (const id in rows) if (rows[id]._t && rows[id].offsetParent) { q.kids(rows[id], rows[id]._t); setAge(rows[id], rows[id]._t); }
  };
  const clear = () => { q.clear(); for (const id in rows) { rows[id].remove(); delete rows[id]; } };
  return { rows, render, tick, clear };
}

// Tasks that need you, newest update first, each id once (a later copy wins). The task on screen is left out.
function arrivals(shown, arr, visible) {
  const byId = new Map();
  for (const x of shown.concat(arr)) byId.set(x.id, x);
  return [...byId.values()]
    .filter((x) => x.state === "needs" && !(visible && x.id === visible.id))
    .sort((a, b) => (a.at < b.at ? 1 : a.at > b.at ? -1 : 0));
}

// List order in every block: newest created first, ties by id desc, as the desktop's newest_first.
// An update never moves a row.
const newest = (a, b) => b.made - a.made || (a.id < b.id ? 1 : a.id > b.id ? -1 : 0);

const KIND = { "needs-you": "needs", working: "working", idle: "idle" };
const cap1 = (s) => s.charAt(0).toUpperCase() + s.slice(1).replace(/-/g, " ");
// Merge a list answer into the task objects, one per id. Returns the tasks that just started to need you.
function applyTasks(byMap, j, first) {
  const arrivals = [], seen = new Set();
  (j.tasks || []).forEach((a) => {
    seen.add(a.id);
    const st = KIND[a.group] || "idle", at = Date.parse(a.since || a.updatedAt) || Date.now();
    let t = byMap.get(a.id);
    if (!t) {
      t = { id: a.id, term: [], files: [], state: st };
      byMap.set(a.id, t);
      if (st === "needs" && !first) arrivals.push(t);
    }
    // After a reply the agent may still look like it waits; that unchanged wait stays "Working" until the hold ends.
    // The hold fits only that wait (same state and update time), so a new wait or failure shows at once.
    const key = a.state + "|" + a.updatedAt;
    const held = t.hold > Date.now() && st === "needs" && t.holdKey === key;
    if (!held) {
      t.hold = 0;
      // A new wait, or a wait that changed: its choices come only from a screen read that started after it (t.wn).
      const arrive = t.state !== "needs" && st === "needs";
      if (arrive) arrivals.push(t);
      if (arrive || (t.key !== undefined && t.key !== key && (t.state === "needs" || st === "needs"))) {
        t.wn = (t.wn || 0) + 1; t.fresh = false;
      }
      t.state = st;
    }
    t.key = key;
    const label = t.state === "working" ? "Working" : cap1(String(a.state || "idle"));
    const made = Date.parse(a.createdAt) || 0;
    Object.assign(t, { title: a.title, project: a.project || "", stage: a.stage || "", label, at, made,
      raw: a.state, parent: a.parentId || null, subs: a.subtasks || [], reason: a.reason || "" });
    // A task that waits at a manual gate; its stage and Back to list come with the task read.
    t.waits = a.waits === "approve" ? "approve" : null;
    if (!t.waits) t.approve = null;
  });
  for (const id of [...byMap.keys()]) if (!seen.has(id)) byMap.delete(id);
  return arrivals;
}

// The row of a stage answer, shown at once; the next poll confirms it.
function applyRow(t, a) {
  const st = KIND[a.group] || "idle", label = st === "working" ? "Working" : cap1(String(a.state || "idle"));
  Object.assign(t, { state: st, label, stage: a.stage || t.stage, raw: a.state, key: a.state + "|" + a.updatedAt, hold: 0,
    waits: a.waits === "approve" ? "approve" : null });
}

// The font that fits the shell's grid to the width of the terminal area: the phone never sets the
// grid (T-0498). per: the cell width per px of font. Under 7 px the grid pans sideways instead.
// null when the area is not laid out (hidden).
const clamp = (v, lo, hi) => Math.min(hi, Math.max(lo, v));
function fontFor(width, cols, per) {
  if (!(width > 0 && cols > 0 && per > 0)) return null;
  const font = clamp(Math.floor((width / (cols * per)) * 100) / 100, 7, 13);
  return { font, pan: cols * per * font > width + 0.5 };
}
// Sets --term-font on the terminal area for a grid of `cols` columns; gives the cell width in px,
// or null. The gauge is a hidden run of 10 cells in the lines' font.
function fitFont(term, lines, gauge, cols) {
  // A view that slides in is scaled: the rect has the scale, clientWidth has not.
  const scale = lines.offsetWidth > 0 ? lines.getBoundingClientRect().width / lines.offsetWidth || 1 : 1;
  const cellOf = () => gauge.getBoundingClientRect().width / scale / 10;
  const per = cellOf() / parseFloat(getComputedStyle(gauge).fontSize);
  const f = fontFor(lines.clientWidth, cols, per);
  if (!f) return null;
  term.style.setProperty("--term-font", f.font + "px");
  // A minimum font size or text autosizing draws bigger letters than asked, and the computed size
  // may not say so: the cells follow the drawn size, or the runs cut their text. Up to half a px a
  // cell is whole-px rounding of each letter (Chrome on Linux), not a bigger font.
  gauge.style.fontSize = f.font + "px";
  const cell = cellOf();
  gauge.style.fontSize = "";
  const seen = cell - per * f.font > 0.6 ? cell / per : 0;
  const drawn = Math.max(parseFloat(getComputedStyle(lines).fontSize), seen);
  if (!(drawn > f.font + 0.01)) return per * f.font;
  term.style.setProperty("--term-font", drawn + "px");
  return per * drawn;
}
// The line over the terminal.
function caption(noShell, capAt, now, max) {
  if (noShell) return "The terminal is not open on the Mac";
  if (!capAt) return "Loading the screen";
  const c = Math.floor((now - capAt) / 1000);
  return "Last " + max + " lines, updated " + (c < 2 ? "just now" : c + " s ago");
}

// "4001 / 4000" when the trimmed text has more than `max` characters, as the daemon counts a reply
// and a reason; else null. Fields take any length, so a paste is never cut.
const overLimit = (text, max) => {
  const n = [...text.trim()].length;
  return n > max ? `${n} / ${max}` : null;
};

const api = {
  overLimit, fontFor, fitFont, caption, applyTasks, newest, vThumb, applyRow, arrivals, texts, asks, parse, menuRow, askRow, chips, merge, lastText, questionLast, markCard, chipEl, cap1,
  h, ic, age, waitWord, stateEl, projEl, waitEl, fileRows, pane, listView,
};
if (typeof module !== "undefined") module.exports = api;
else window.NxTerm = api;
})();
