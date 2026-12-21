"use strict";
// The theme of this phone: System, Light or Dark, kept in localStorage. Loaded in <head> before the
// CSS, so data-theme is set before the first paint (no light flash before dark).
(() => {
const KEY = "natamux-theme", CHOICES = ["system", "light", "dark"];
const PAGE = { light: "#ebebec", dark: "#1d1f23" }; // --page of each theme, for the browser bar
const mq = matchMedia("(prefers-color-scheme: dark)");
const fns = [];
// Private mode may throw on any storage access: the choice is then System.
const load = () => {
  try { const v = localStorage.getItem(KEY); return CHOICES.includes(v) ? v : "system"; } catch { return "system"; }
};
let choice = load();
const resolved = () => (choice === "system" ? (mq.matches ? "dark" : "light") : choice);
function apply() {
  const t = resolved();
  document.documentElement.dataset.theme = t;
  // Each meta keeps its media query; a fixed choice gives both the same colour.
  document.querySelectorAll('meta[name="theme-color"]').forEach((m) => {
    const own = /dark/.test(m.media) ? PAGE.dark : PAGE.light;
    m.content = choice === "system" ? own : PAGE[t];
  });
  fns.forEach((fn) => fn(t));
}
mq.addEventListener("change", () => { if (choice === "system") apply(); });
apply();
window.NxTheme = {
  get: () => choice,
  set(c) {
    if (!CHOICES.includes(c)) return;
    choice = c;
    try { localStorage.setItem(KEY, c); } catch { /* private mode: kept for this visit only */ }
    apply();
  },
  onChange: (fn) => { fns.push(fn); },
};
})();
