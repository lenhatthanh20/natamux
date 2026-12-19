"use strict";
// Animation helpers. Every wait goes through M(), so under reduced motion all of it is instant
// and no animation or transition is ever started.
(() => {
const $$ = (s, r = document) => [...r.querySelectorAll(s)];
const mk = (cls, txt) => {
  const e = document.createElement("span");
  e.className = cls;
  if (txt !== undefined) e.textContent = txt;
  return e;
};
// 1 normally, 0 when motion is reduced (the media query sets --m to 0).
const M = () => +getComputedStyle(document.documentElement).getPropertyValue("--m") || 0;
const later = (fn, ms) => setTimeout(fn, ms * M());
const wait = (ms) => new Promise((ok) => later(ok, ms));

// Play a one-shot animation class; remove it when it ends so it never blocks later transforms.
function anim(el, cls) {
  if (!el || !M()) return;
  el.classList.remove(cls);
  void el.offsetWidth;
  el.classList.add(cls);
  const done = () => el.classList.remove(cls);
  el.addEventListener("animationend", (e) => { if (e.target === el) done(); }, { once: true });
  setTimeout(done, 900);
}
// Change state with no transition (first paint of a screen).
function quiet(els, fn) {
  els.forEach((e) => e.classList.add("nt"));
  fn();
  void els[0].offsetWidth;
  els.forEach((e) => e.classList.remove("nt"));
}
// Number roll: each digit is a column of 0-9 that slides to its digit. A new digit count rebuilds without motion.
function roll(el, n) {
  const s = String(n);
  if (el._s === s) return;
  const same = el._s && el._s.length === s.length;
  if (!same) {
    el.replaceChildren(...[...s].map(() => {
      const rc = mk("rc");
      rc.append(...[..."0123456789"].map((d) => mk("", d)));
      const rd = mk("rd");
      rd.append(rc);
      return rd;
    }));
  }
  const cols = $$(".rc", el);
  if (!same) cols.forEach((c) => c.classList.add("nt"));
  [...s].forEach((d, i) => { cols[i].style.transform = `translateY(${-d * 10}%)`; });
  if (!same) {
    void el.offsetWidth;
    cols.forEach((c) => c.classList.remove("nt"));
  }
  el._s = s;
}
// A row that moved by dy starts at its old place and slides to the new one.
function flip(li, dy) {
  li.style.transition = "none";
  li.style.transform = `translateY(${dy}px)`;
  void li.offsetWidth;
  li.style.transition = "transform var(--d-l) var(--ease-out)";
  li.style.transform = "";
  setTimeout(() => { li.style.transition = ""; }, 400);
}
function playIn(list) {
  list.filter((li) => li.offsetParent).forEach((li, i) => {
    li.style.animationDelay = Math.min(i, 8) * 30 * M() + "ms";
    anim(li, "in");
    setTimeout(() => { li.style.animationDelay = ""; }, 900);
  });
}

// One finger or mouse drag. start() says whether to follow it; move() returns false to give up.
function track(el, { start, move, end }) {
  let on = false, x0, y0, lx, lt, v = 0;
  const down = (x, y, e) => {
    if (!start(x, y, e)) return false;
    on = true; x0 = x; y0 = y; lx = x; lt = performance.now(); v = 0;
    return true;
  };
  const mv = (x, y, ev) => {
    if (!on) return;
    if (move(x - x0, y - y0, ev) === false) { on = false; return; }
    const t = performance.now();
    v = (x - lx) / (t - lt || 1); lx = x; lt = t;
  };
  const up = () => { if (!on) return; on = false; end(v); };
  el.addEventListener("touchstart", (e) => down(e.touches[0].clientX, e.touches[0].clientY, e), { passive: true });
  el.addEventListener("touchmove", (e) => mv(e.touches[0].clientX, e.touches[0].clientY, e), { passive: false });
  el.addEventListener("touchend", up);
  el.addEventListener("touchcancel", up);
  el.addEventListener("mousedown", (e) => {
    if (!down(e.clientX, e.clientY, e)) return;
    const m = (ev) => mv(ev.clientX, ev.clientY, ev);
    const u = () => { removeEventListener("mousemove", m); removeEventListener("mouseup", u); up(); };
    addEventListener("mousemove", m);
    addEventListener("mouseup", u);
  });
}

// Rubber band: the pull gets heavier the further it goes. run() fetches; it may be slow.
const band = (dy) => 120 * (1 - Math.exp(-Math.max(0, dy) / 220));
function pullRefresh({ sc, pull, ai, can, run }) {
  const ticks = $$("line", ai);
  let engaged = false, pd = 0, busy = false;
  // Each tick is a little lighter than the one before, like a native activity indicator.
  const set = (d) => {
    const n = Math.round(Math.min(1, d / 64) * 8);
    ticks.forEach((l, i) => { l.style.opacity = i < n ? String(1 - i * 0.1) : "0"; });
  };
  const stopClick = (e) => { e.stopPropagation(); e.preventDefault(); };
  async function hold() {
    if (busy) return;
    busy = true;
    pull.classList.add("snap");
    pull.style.transform = "translateY(56px)";
    set(64);
    ai.classList.add("ai-spin");
    await Promise.all([run(), wait(500)]);
    pull.style.transform = "";
    later(() => { set(0); ai.classList.remove("ai-spin"); }, 200);
    later(() => { pull.classList.remove("snap"); busy = false; }, 340);
  }
  track(sc, {
    start: () => sc.scrollTop <= 0 && can() && !busy,
    move: (dx, dy, ev) => {
      if (!engaged) {
        if (dy < -6 || Math.abs(dx) > Math.abs(dy) + 6) return false;
        if (dy < 6) return;
        engaged = true;
        pull.classList.remove("snap");
        pull.classList.add("dragging");
      }
      if (ev.cancelable) ev.preventDefault();
      pd = band(dy);
      pull.style.transform = `translateY(${pd}px)`;
      set(pd);
    },
    end: () => {
      const was = engaged, d = pd;
      engaged = false; pd = 0;
      if (!was) return;
      // A pull is not a tap: drop the click that may follow on a row.
      pull.classList.remove("dragging");
      addEventListener("click", stopClick, true);
      setTimeout(() => removeEventListener("click", stopClick, true), 0);
      if (d >= 64) { hold(); return; }
      pull.classList.add("snap");
      pull.style.transform = "";
      set(0);
      later(() => pull.classList.remove("snap"), 340);
    },
  });
  return hold;
}

// Large title fold: scroll-linked, no timers.
function fold(sc, nav) {
  const clamp = (x) => Math.min(1, Math.max(0, x)).toFixed(3);
  const f = () => {
    const y = sc.scrollTop;
    nav.style.setProperty("--gp", clamp(y / 44));
    nav.style.setProperty("--tp", clamp((y - 24) / 24));
  };
  sc.addEventListener("scroll", f, { passive: true });
  f();
  return f;
}

// Swipe back from the left edge: the top view follows the finger, the view under it comes forward.
function edgeSwipe(edge, k, v, under, done) {
  let W = 0, cur = 0;
  track(edge, {
    start: () => { W = v.offsetWidth; cur = 0; v.classList.add("drag"); under.classList.add("drag"); return true; },
    move: (dx, dy, ev) => {
      cur = Math.max(0, dx);
      if (ev.cancelable) ev.preventDefault();
      const p = cur / W;
      v.style.transform = `translateX(${cur}px)`;
      under.style.transform = k === "task"
        ? `scale(${0.94 + 0.06 * p})` : `translateX(${-0.28 * W * (1 - p)}px)`;
      under.style.setProperty("--dim", String((k === "task" ? 0.2 : 0.14) * (1 - p)));
    },
    end: (vel) => {
      const pop = cur > 4 && (cur > W * 0.35 || vel > 0.6);
      v.classList.remove("drag");
      under.classList.remove("drag");
      void v.offsetWidth;
      under.style.transform = "";
      under.style.removeProperty("--dim");
      v.style.transform = "";
      done(pop);
    },
  });
}

// Shared element: a card grows from the tapped row to the task page, and shrinks back.
// clip-path keeps the 14 px corners round; scale stays as the fallback.
const CLIP = typeof CSS !== "undefined" && CSS.supports("clip-path", "inset(1px round 2px)");
function rowBox(li, scr) {
  if (!li || !li.offsetParent) return null;
  const r = li.getBoundingClientRect(), s = scr.getBoundingClientRect();
  const box = { x: r.left - s.left, y: r.top - s.top, w: r.width, h: r.height, W: s.width, H: s.height };
  return box.y + box.h > 60 && box.y < box.H - 60 ? box : null;
}
function moAt(mo, b) {
  if (!CLIP) {
    mo.style.transform = b ? `translate(${b.x}px,${b.y}px) scale(${b.w / b.W},${b.h / b.H})` : "none";
    return;
  }
  mo.style.transform = "none";
  mo.style.clipPath = b
    ? `inset(${b.y}px ${b.W - b.x - b.w}px ${b.H - b.y - b.h}px ${b.x}px round 14px)`
    : "inset(0px 0px 0px 0px round 0px)";
}
const moStart = (mo, row, b, a) => {
  mo.style.setProperty("--mo-card", getComputedStyle(row.closest(".rows")).backgroundColor);
  mo.className = "morph on" + (CLIP ? " clip" : "");
  moAt(mo, b);
  mo.style.setProperty("--mo-a", a);
  void mo.offsetWidth;
};
function grow(mo, row, b, v) {
  moStart(mo, row, b, "1");
  row.classList.add("ghost");
  v.classList.add("mo-in");
  mo.classList.add("go");
  moAt(mo, null);
  mo.style.setProperty("--mo-a", "0");
  setTimeout(() => { mo.className = "morph"; row.classList.remove("ghost"); v.classList.remove("mo-in"); }, 380);
}
function shrink(mo, row, b, v) {
  moStart(mo, row, null, "0");
  row.classList.add("ghost");
  v.classList.add("mo-out");
  mo.classList.add("go");
  moAt(mo, b);
  mo.style.setProperty("--mo-a", "1");
  later(() => { row.classList.remove("ghost"); mo.classList.add("fade"); mo.classList.remove("on"); }, 360);
  later(() => { mo.className = "morph"; v.classList.remove("mo-out"); }, 500);
}

// Notification banner at a place ("bottom", "top" or "nav"): stays 4 s, paused while touched.
// bar: a bar over the list's bottom edge; a row behind it is not visible.
function toast(el, scr, onTap, sc, bar) {
  let t;
  const on = () => el.dataset.on === "true";
  const hide = () => { clearTimeout(t); el.dataset.on = "false"; sc.style.paddingBottom = ""; };
  const arm = () => { clearTimeout(t); t = setTimeout(hide, 4000); };
  ["pointerdown", "mouseenter", "focusin"].forEach((e) => el.addEventListener(e, () => clearTimeout(t)));
  ["mouseleave", "focusout"].forEach((e) => el.addEventListener(e, arm));
  // A tap anywhere else ends the banner early.
  scr.addEventListener("pointerdown", (e) => { if (!el.contains(e.target)) hide(); }, true);
  el.addEventListener("click", onTap);
  const show = (at) => {
    if (el.dataset.at !== at) quiet([el], () => { el.dataset.at = at; });
    el.dataset.on = "true";
    arm();
  };
  // Bottom, else top, whichever touches no visible row (rows at their final places: a FLIP move may still run).
  // Neither: bottom, and the list scrolls up past the banner.
  const place = (lis) => {
    const op = el.offsetParent.getBoundingClientRect(), gap = 8;
    const floor = bar && bar.offsetParent ? bar.getBoundingClientRect().top - op.top : op.height;
    sc.style.paddingBottom = ""; // a recheck starts from the plain list
    const measure = () => lis.filter((li) => li && li.offsetParent).map((li) => {
      const r = li.getBoundingClientRect(), dy = new DOMMatrix(getComputedStyle(li).transform).m42;
      return [r.top - op.top - dy, r.bottom - op.top - dy];
    }).filter(([a, b]) => b > 0 && a < floor);
    const box = measure();
    const spot = (at) => {
      quiet([el], () => { el.dataset.at = at; });
      return [el.offsetTop - gap, el.offsetTop + el.offsetHeight + gap];
    };
    const clear = ([a, b]) => box.every(([ra, rb]) => rb <= a || ra >= b);
    // An arrival in the last 170 px prefers the clear top spot.
    const low = box.some(([, rb]) => rb > floor - 170);
    if (low && clear(spot("top"))) return "top";
    const bottom = spot("bottom");
    if (clear(bottom)) return "bottom";
    if (clear(spot("top"))) return "top";
    spot("bottom");
    // Reserve the whole way from the list's bottom edge up to the banner top, home inset included.
    sc.style.paddingBottom = sc.getBoundingClientRect().bottom - (op.top + el.offsetTop) + gap + "px";
    // Each scroll may bring another announced row into view, so measure again until none is below the banner top.
    for (let i = 0; i <= lis.length; i++) {
      const d = Math.max(...measure().map(([, rb]) => rb)) - bottom[0], was = sc.scrollTop;
      if (!(d > 0)) break;
      sc.scrollTop += d;
      if (sc.scrollTop === was) break;
    }
    return "bottom";
  };
  // True when the shown banner covers any of these rows right now (resize, scroll).
  const hits = (lis) => {
    if (!on()) return false;
    const b = el.getBoundingClientRect();
    return lis.some((li) => {
      if (!li || !li.offsetParent) return false;
      const r = li.getBoundingClientRect();
      return r.bottom > b.top && r.top < b.bottom;
    });
  };
  // The viewport or the scroll can move a row under its banner between polls: place again, the expiry stays.
  // Only on overlap, so the scroll adjustments of place() are not fought.
  const watch = (rowsOf, again) => {
    const check = () => { if (hits(rowsOf())) again(); };
    window.addEventListener("resize", check);
    sc.addEventListener("scroll", check, { passive: true });
  };
  return { on, hide, show, place, hits, watch };
}

// Terminal follow: stays at the end while lines arrive, a "n new lines" pill when scrolled up, edge fades.
function follower({ term, pane, pill, num, covers }) {
  const f = { follow: true, unseen: 0, auto: false };
  f.atEnd = () => term.scrollHeight - term.scrollTop - term.clientHeight < 24;
  // The unseen count is kept while the pill is hidden; sync() shows it again once nothing covers it.
  f.sync = () => { pill.dataset.on = String(f.want && !covers()); };
  f.show = (on) => { f.want = on; f.sync(); };
  f.fades = () => {
    pane.classList.toggle("fade-t", term.scrollTop > 8);
    pane.classList.toggle("fade-b", !f.atEnd());
  };
  // Smooth through CSS scroll-behavior (off under reduced motion); a jump when the way is longer than a screen.
  f.end = (instant) => {
    f.auto = true;
    f.follow = true;
    const to = term.scrollHeight - term.clientHeight;
    term.scrollTo({ top: to, behavior: instant || to - term.scrollTop > term.clientHeight ? "instant" : "auto" });
    clearTimeout(f.t);
    f.t = setTimeout(() => { f.auto = false; }, 500);
  };
  f.note = (n) => {
    f.unseen += n;
    num.textContent = f.unseen > 99 ? "99+" : f.unseen;
    f.show(true);
  };
  f.reset = () => { f.follow = true; f.unseen = 0; f.show(false); };
  term.addEventListener("scroll", () => {
    f.fades();
    f.sync();
    if (f.auto && !f.atEnd()) return;
    f.follow = f.atEnd();
    if (f.follow) { f.unseen = 0; f.show(false); }
  }, { passive: true });
  ["wheel", "touchstart", "mousedown", "keydown"]
    .forEach((ev) => term.addEventListener(ev, () => { f.auto = false; }, { passive: true }));
  pill.addEventListener("click", () => { f.unseen = 0; f.show(false); f.end(); });
  return f;
}

// The 10-slot code field: letters fill the slots one by one; a wrong code shakes them.
function slots(code, otp, btn, hintEl, base) {
  const cells = [], nodes = [];
  for (let i = 0; i < 10; i++) {
    if (i === 5) nodes.push(mk("gap"));
    const s = mk("slot");
    s.setAttribute("aria-hidden", "true");
    cells.push(s);
    nodes.push(s);
  }
  otp.prepend(...nodes);
  const paint = (play) => {
    const v = code.value.toUpperCase().replace(/[^A-Z0-9]/g, "").slice(0, 10);
    if (code.value !== v) code.value = v;
    const focused = document.activeElement === code;
    cells.forEach((s, i) => {
      const ch = v[i] || "";
      if (s.textContent !== ch) { s.textContent = ch; if (ch && play) anim(s, "fill"); }
      s.classList.toggle("cur", focused && i === Math.min(v.length, 9));
    });
    btn.disabled = v.length < 10;
  };
  const hint = (msg, bad) => {
    hintEl.textContent = msg;
    hintEl.classList.toggle("bad", bad);
    otp.setAttribute("aria-invalid", String(bad));
    code.setAttribute("aria-invalid", String(bad));
    if (bad) { anim(hintEl, "enter"); anim(otp, "shake"); }
  };
  const label = (icon, text) => {
    const l = btn.querySelector(".lab");
    l.replaceChildren(...(icon ? [icon] : []), text);
    anim(l, "pop");
  };
  code.addEventListener("input", () => {
    paint(true);
    if (otp.getAttribute("aria-invalid") === "true") hint(base, false);
  });
  ["focus", "blur"].forEach((e) => code.addEventListener(e, () => paint(false)));
  return { paint, hint, label };
}

// Action sheet: the scrim fades in, the sheet slides up; a tap outside or Escape closes it.
function sheet(scrim, no, yes, onYes) {
  const close = () => { scrim.dataset.on = "false"; };
  no.addEventListener("click", close);
  yes.addEventListener("click", () => { close(); onYes(); });
  scrim.addEventListener("click", (e) => { if (e.target === scrim) close(); });
  addEventListener("keydown", (e) => { if (e.key === "Escape" && scrim.dataset.on === "true") close(); });
  return { open: () => { scrim.dataset.on = "true"; later(() => no.focus(), 60); } };
}

const api = {
  M, later, wait, anim, quiet, roll, flip, playIn, track, pullRefresh, fold, edgeSwipe, rowBox, grow, shrink,
  toast, follower, slots, sheet,
};
if (typeof module !== "undefined") module.exports = api;
else window.NxMotion = api;
})();
