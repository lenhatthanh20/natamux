"use strict";
// The open task left the list. Done or cancelled: its view stays, with that word and its summary,
// until the user leaves it. Deleted or without a workspace: back to the list. The drafts stay either way.
(() => {
const WORD = { done: "Done", cancelled: "Cancelled" };
const enc = encodeURIComponent;

// A task answer that says done or cancelled ends the open view: the lines and the drafts stay, it
// waits for nothing and has no terminals to pick. false: the task goes on.
function end(S, t, j) {
  const word = WORD[j.state];
  if (!word) return false;
  Object.assign(t, { ended: word, endedAt: Date.parse(j.updatedAt), state: "idle", label: word, waits: null,
    approve: null, question: null, summary: j.summary || "", pr: j.pr || null, files: Array.isArray(j.files) ? j.files : [],
    filesErr: false, terms: [] });
  S.hold = null;
  if (!t.term.length) S.noShell = true; // no read will bring lines
  return true;
}

// The rows of a list answer, without those from before the end of an ended task: they would bring
// its old state back. A newer row is a reopen and gets a new task object.
const current = (byMap, rows) => rows.filter((a) => {
  const t = byMap.get(a.id);
  if (!t || !t.ended) return true;
  const reopened = Date.parse(a.updatedAt) > t.endedAt;
  if (reopened) byMap.delete(a.id);
  return reopened;
});

// d.S is the page state. d.drop() clears the open task and shows the list; d.show(t) draws an ended
// task; d.reopen(t) opens the task's new row. Returns a function that runs after each list answer.
function watch(d) {
  const { S, byMap, api, down } = d;
  async function left(t) {
    if (!S.depth) return d.drop();
    if (t.ended || t.asking) return;
    const ep = S.ep, vis = S.vis;
    t.asking = true;
    const r = await api(`/tasks/${enc(t.id)}`);
    t.asking = false;
    if (ep !== S.ep || vis !== S.vis || S.cur !== t || byMap.has(t.id)) return; // the page moved on
    if (r.status === 401) return d.unauth();
    if (down(r)) return; // the next list poll asks again
    if (!(r.ok && r.j && end(S, t, r.j))) return d.drop();
    d.show(t);
  }
  return () => {
    const t = S.cur, now = t && byMap.get(t.id);
    if (!t || now === t) return;
    if (!now) left(t);
    else if (S.depth) d.reopen(now); // it came back: reopened on the Mac
    else d.drop();
  };
}

const api = { watch, end, current };
if (typeof module !== "undefined") module.exports = api;
else window.NxEnded = api;
})();
