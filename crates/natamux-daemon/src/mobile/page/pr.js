"use strict";
// The pull request chip of the task header. `chip` is pure, so Node tests can load this file too.
(() => {
const CHECKS = { passing: "checks passed", failing: "checks failed", pending: "checks running" };

// What the chip shows for the `pr` of a task answer, or null when the task has none. `href` is set
// only for an https address. Checks count only while the pull request can still change.
function chip(pr) {
  if (!pr) return null;
  const name = Number.isInteger(pr.number) ? `PR #${pr.number}` : "PR";
  const href = typeof pr.url === "string" && pr.url.startsWith("https://") ? pr.url : null;
  const checks = pr.state === "open" || pr.state === "draft" ? CHECKS[pr.checks] : undefined;
  // "open" goes without saying next to a word about the checks.
  let text = pr.state && !(pr.state === "open" && checks) ? `${name} ${pr.state}` : name;
  if (checks) text += ", " + checks;
  return { text, href, checks: checks ? pr.checks : "none" };
}

// Server text only ever goes through textContent. The element stays, so a poll never loses a tap.
function paint(a, pr) {
  const c = chip(pr);
  a.hidden = !c;
  if (!c) return;
  a.textContent = c.text;
  a.dataset.checks = c.checks;
  if (c.href) a.href = c.href; else a.removeAttribute("href");
}

if (typeof module !== "undefined") module.exports = { chip };
else window.NxPr = { paint };
})();
