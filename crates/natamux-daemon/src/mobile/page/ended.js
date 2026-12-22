"use strict";
// The open task left the list. Done or cancelled: its view stays, with that word and its summary,
// until the user leaves it. Deleted or without a workspace: back to the list. The drafts stay either way.
(() => {
const WORD = { done: "Done", cancelled: "Cancelled" };
const enc = encodeURIComponent;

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
    const word = r.ok && r.j && WORD[r.j.state];
    if (!word) return d.drop();
    // An ended task waits for nothing, so no approval bar and no answer chips.
    Object.assign(t, { ended: word, state: "idle", label: word, waits: null, approve: null, question: null,
      summary: r.j.summary || "", files: Array.isArray(r.j.files) ? r.j.files : [], filesErr: false });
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

const api = { watch };
if (typeof module !== "undefined") module.exports = api;
else window.NxEnded = api;
})();
