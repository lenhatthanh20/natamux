"use strict";
// The changed files of the open task, under its stage files: names and line counts, never code.
// `read` and `look` are pure, so Node tests can load this file too.
(() => {
const WORD = { M: "Modified", A: "Added", D: "Deleted", R: "Renamed", U: "New file", C: "Conflict" };
const lines = (sign, n) => (n > 0 ? sign + n : "");

// What the page keeps of an answer: the list, or the note that stands in for it.
function read(r) {
  if (r.ok && r.j && Array.isArray(r.j.changes)) return r.j;
  // The Mac says why there is nothing to compare, such as a branch with two merge bases.
  if (r.status === 409 && r.j && typeof r.j.message === "string") return { note: r.j.message };
  return { note: "Could not load the changed files. Retrying." };
}

// What the section shows. `list` is what `read` gave, or nothing before the first answer.
function look(list) {
  if (!list) return { sum: [], rows: [], note: "Loading..." };
  if (list.note) return { sum: [], rows: [], note: list.note };
  const rows = list.changes.map((c) => ({
    mark: WORD[c.status] ? c.status : "M", path: String(c.path), from: c.originalPath || "",
    added: lines("+", c.added), removed: lines("\u2212", c.removed),
  }));
  if (!rows.length) return { sum: [], rows, note: "No changed files yet" };
  const left = list.files - rows.length;
  return {
    sum: [list.files === 1 ? "1 file" : `${list.files} files`, lines("+", list.added), lines("\u2212", list.removed)],
    rows, note: left > 0 ? `${left} more on the Mac` : "",
  };
}

// S is the page state. load() reads the list while the Files tab is on screen; paint(t) draws what
// the task has.
function setup({ S, api, h, unauth, box, sum }) {
  let drawn = "", busy = 0; // busy: the visit with a read in flight
  const counts = (added, removed) => [h("span", "c-add", added), h("span", "c-del", removed)];
  function rowEl(c) {
    const li = h("li"), row = h("div", "crow"), mark = h("span", "c-st", c.mark), name = h("span", "cname", c.path);
    const n = h("span", "c-n");
    mark.dataset.s = c.mark;
    mark.setAttribute("role", "img");
    mark.setAttribute("aria-label", WORD[c.mark]);
    if (c.from) name.append(h("small", "", "from " + c.from));
    n.append(...counts(c.added, c.removed));
    row.append(mark, name, n);
    li.append(row);
    return li;
  }
  function noteEl(text) {
    const li = h("li");
    li.append(h("p", "nofiles", text));
    return li;
  }
  function paint(t) {
    const v = look(t.changes), now = JSON.stringify(v);
    if (now === drawn) return; // a poll with the same answer keeps the rows
    drawn = now;
    const [files, added, removed] = v.sum;
    sum.replaceChildren(...(files ? [h("span", "", files), ...counts(added, removed)] : []));
    box.replaceChildren(...v.rows.map(rowEl), ...(v.note ? [noteEl(v.note)] : []));
  }
  async function load() {
    const t = S.cur, ep = S.ep, vis = S.vis;
    if (!t || S.tab !== "files" || S.depth !== 1 || !S.paired || busy === vis) return;
    busy = vis;
    const r = await api(`/tasks/${encodeURIComponent(t.id)}/changes`);
    if (busy === vis) busy = 0;
    if (S.cur !== t || ep !== S.ep || vis !== S.vis) return; // the page moved on
    if (r.status === 401) return unauth();
    t.changes = read(r);
    paint(t);
  }
  return { load, paint };
}

if (typeof module !== "undefined") module.exports = { read, look };
else window.NxChanges = { setup };
})();
