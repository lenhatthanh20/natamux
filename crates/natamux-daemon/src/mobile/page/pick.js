"use strict";
// The terminals of a task: which one the phone opens, and the row of pills that picks another.
// The rules have no DOM, so Node tests can load this file; `picker` runs in the browser only.
(() => {
const GROUPS = ["needs-you", "working", "idle"];
const SAY = { "needs-you": "needs you", working: "working", idle: "idle" };
const HEAD = { "needs-you": "Needs you", working: "Working", idle: "Idle" };
const num = (x) => Number(x.name);
const byNum = (a, b) => num(a) - num(b);

// The `terminals` of a task answer, checked, by number. Anything else in the answer is dropped.
function clean(list) {
  const str = (v) => (typeof v === "string" && v ? v : null);
  return (Array.isArray(list) ? list : [])
    .filter((x) => x && typeof x.name === "string" && /^[1-9]\d{0,2}$/.test(x.name))
    .map((x) => ({ name: x.name, stage: str(x.stage), agent: str(x.agent),
      group: GROUPS.includes(x.group) ? x.group : "idle",
      // null: the Mac cannot tell what runs there (Windows); `cuts` then looks for an input area.
      ...(x.program === null && { program: null }),
      // The Mac can stop the turn that runs there (stop.js).
      ...(x.stop === true && { stop: true }),
      // Names the wait of an agent on no stage, whose question has no id (reply.js).
      ...(typeof x.wait === "number" && { wait: x.wait }) }))
    .sort(byNum);
}
// Whether the question rules skip an input area of this terminal's screen (prompt.js): an agent runs there,
// or the Mac cannot tell what runs (`program: null`). A program name and no agent, or no field: no cut.
// Never on the alternate screen (alt): a full-screen program's rows are all its own screen.
const cuts = (x, alt) => !alt && !!x && (!!x.agent || x.program === null);
// Which terminal opens: the agent that needs you, the agent of the task's stage, any working
// agent, terminal 1, the lowest number. null: no terminal is open.
function pick(terms, stage) {
  const all = [...terms].sort(byNum), agents = all.filter((x) => x.agent);
  const same = (x) => !!x.stage && x.stage.toLowerCase() === String(stage || "").toLowerCase();
  const hit = agents.find((x) => x.group === "needs-you") || agents.find(same)
    || agents.find((x) => x.group === "working") || all.find((x) => x.name === "1") || all[0];
  return hit ? hit.name : null;
}
// The row: needs you first, then working, then idle; by number inside a group.
const order = (terms) => [...terms].sort((a, b) => GROUPS.indexOf(a.group) - GROUPS.indexOf(b.group) || byNum(a, b));
// "Review" for an agent on a stage, else "Terminal 2".
function label(x) {
  if (!x.agent || !x.stage) return "Terminal " + x.name;
  return x.stage.charAt(0).toUpperCase() + x.stage.slice(1).replace(/-/g, " ");
}
const aria = (x) => (x.agent && x.stage ? `${label(x)}, terminal ${x.name}` : label(x)) + ", " + SAY[x.group];

const dot = (h, g) => { const d = h("i", "tp-dot"); d.dataset.g = g; return d; };

// The sheet behind the count button: every terminal, in state groups. A tap on a row picks it; a
// tap outside, Escape or a swipe down closes it.
function pickSheet({ scrim, sheet, list }, fx, h, view, onPick) {
  function fill() {
    const { terms, cur } = view(), rows = [];
    for (const g of GROUPS) {
      const of = terms.filter((x) => x.group === g);
      if (of.length) rows.push(h("h3", "ts-h", HEAD[g]));
      of.forEach((x) => {
        const b = h("button", "ts-row");
        b.type = "button"; b.dataset.n = x.name;
        b.append(dot(h, x.group), h("b", "", label(x)),
          h("small", "", (x.agent || "shell") + (x.name === cur ? " · on screen" : "")));
        rows.push(b);
      });
    }
    list.replaceChildren(...rows);
  }
  const on = () => scrim.dataset.on === "true";
  const close = () => { scrim.dataset.on = "false"; sheet.style.transform = ""; };
  const open = () => {
    fill(); scrim.dataset.on = "true";
    fx.later(() => { const b = list.querySelector("[data-n]"); if (b) b.focus(); }, 60);
  };
  let dy = 0;
  // A drag that ends on a row must not pick it.
  list.addEventListener("click", (e) => {
    const b = e.target.closest("[data-n]");
    if (dy > 8) { dy = 0; return; }
    if (b) { close(); onPick(b.dataset.n); }
  });
  scrim.addEventListener("click", (e) => { if (e.target === scrim) close(); });
  addEventListener("keydown", (e) => { if (e.key === "Escape" && on()) close(); });
  fx.track(sheet, {
    start: () => { dy = 0; return list.scrollTop <= 0; },
    move: (x, y) => {
      dy = Math.max(0, y);
      sheet.style.transition = "none"; sheet.style.transform = dy ? `translateY(${dy}px)` : "";
    },
    end: () => { sheet.style.transition = ""; if (dy > 60) close(); else sheet.style.transform = ""; },
  });
  return { fill, open, close, on };
}

// The row of pills in the task header and its count button.
// els: box, row, all, allDot, allN, scrim, sheet, list. onPick(name) shows that terminal.
function picker({ els, fx, h, onPick }) {
  const { box, row, all } = els;
  let terms = [], cur = null, was = new Map(), shownKey = "";
  const sh = pickSheet(els, fx, h, () => ({ terms, cur }), onPick);
  const pills = () => [...row.children];
  // Places inside the row (it is the offset parent of its pills), so a moving view changes nothing.
  function fit() {
    const lo = row.scrollLeft, hi = lo + row.clientWidth, over = row.scrollWidth > row.clientWidth + 1;
    row.dataset.more = String(over && hi < row.scrollWidth - 1);
    all.hidden = !over;
    // Out of view: the dot of the pill (its first 20 px) cannot be seen.
    const out = (b) => b.offsetLeft + 20 > hi || b.offsetLeft < lo - 1;
    els.allDot.hidden = !pills().some((b) => b.dataset.g === "needs-you" && out(b));
  }
  function mark() {
    pills().forEach((b) => {
      const on = b.dataset.n === cur, lo = b.offsetLeft, hi = lo + b.offsetWidth + 24; // 24: the fade
      b.setAttribute("aria-selected", String(on));
      b.tabIndex = on ? 0 : -1;
      if (!on) return;
      // The pill on screen comes into view, as scrollIntoView with inline "nearest" does.
      if (lo < row.scrollLeft) row.scrollLeft = lo;
      else if (hi > row.scrollLeft + row.clientWidth) row.scrollLeft = hi - row.clientWidth;
    });
    fit();
  }
  function pill(x) {
    const b = h("button", "tp");
    b.type = "button"; b.dataset.n = x.name; b.dataset.g = x.group;
    b.setAttribute("role", "tab"); b.setAttribute("aria-label", aria(x));
    b.append(dot(h, x.group), h("span", "", label(x)));
    // A terminal that starts to need you while another is on screen: its dot pops once.
    if (x.group === "needs-you" && was.has(x.name) && was.get(x.name) !== "needs-you") fx.anim(b.firstChild, "pop");
    return b;
  }
  // The order is set when a list comes in; between lists a pill never moves.
  function render(next, name) {
    terms = order(next); cur = name;
    box.hidden = terms.length < 2;
    const key = JSON.stringify(terms);
    if (key !== shownKey) {
      shownKey = key;
      row.replaceChildren(...terms.map(pill));
      was = new Map(terms.map((x) => [x.name, x.group]));
      els.allN.textContent = `${terms.length} ▾`;
      all.setAttribute("aria-label", `All ${terms.length} terminals`);
    }
    if (sh.on()) sh.fill();
    mark();
  }
  row.addEventListener("click", (e) => { const b = e.target.closest("[data-n]"); if (b) onPick(b.dataset.n); });
  row.addEventListener("scroll", fit, { passive: true });
  addEventListener("resize", fit);
  row.addEventListener("keydown", (e) => {
    if (!["ArrowLeft", "ArrowRight"].includes(e.key)) return;
    const bs = pills(), i = bs.findIndex((b) => b.dataset.n === cur);
    const to = bs[(i + (e.key === "ArrowRight" ? 1 : bs.length - 1)) % bs.length];
    if (to) { onPick(to.dataset.n); to.focus(); }
  });
  all.addEventListener("click", sh.open);
  // Another task: no pill of the last one is compared with its pills.
  const reset = () => { was = new Map(); shownKey = ""; sh.close(); };
  return { render, reset, fit };
}

const api = { clean, cuts, pick, order, label, aria, picker };
if (typeof module !== "undefined") module.exports = api;
else window.NxPick = api;
})();
