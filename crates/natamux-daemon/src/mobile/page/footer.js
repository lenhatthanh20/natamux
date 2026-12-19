"use strict";
// The tab bar of the task list: Tasks, Next waiting, New task, Refresh, This phone. Refresh and
// This phone keep their old ids (#refresh, #logout), so app.js and session.js bind them as before.
(() => {
const $ = (s) => document.querySelector(s);

// d.top() scrolls the list up; d.next() opens the next task that needs you. + belongs to newtask.js.
function setup(d) {
  const next = $("#t-next"), badge = $("#t-badge");
  $("#t-tasks").addEventListener("click", d.top);
  next.addEventListener("click", () => { if (!next.disabled) d.next(); });
  // The count of tasks that need you: the badge, and Next waiting is off at 0.
  function count(n) {
    next.disabled = !n;
    badge.hidden = !n;
    badge.textContent = n > 99 ? "99+" : String(n);
    next.setAttribute("aria-label", n ? `Next waiting task, ${n} need you` : "Next waiting task, none waits");
  }
  return { count };
}

window.NxFooter = { setup };
})();
