// The unsent reply of each task and terminal (reply.js), and the open task that leaves the list (ended.js).
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { test } from "node:test";

globalThis.matchMedia = () => ({ matches: false });
const require = createRequire(import.meta.url);
const { draftKeeper } = require("../../src/mobile/page/reply.js");
const { watch, end, current } = require("../../src/mobile/page/ended.js");

const task = (id, tn = "1", question = null) => ({ id, tn, question, term: [] });
function keeper(first, waits = () => true) {
  const S = { cur: first, hold: null, chip: null }, ta = { value: "" };
  // wait: the terminal on screen has an agent on no stage that waits (app.js).
  const draft = draftKeeper({ S, ta, waits, question: () => S.cur.wait ?? S.cur.question });
  const show = (t) => { S.cur = t; return draft.follow(); };
  const type = (text) => { ta.value = text; draft.typed(); };
  draft.follow();
  return { S, ta, draft, show, type };
}

test("each task and terminal keeps its own text, also across a reset", () => {
  const a = task("T-1"), b = task("T-2"), { ta, draft, show, type } = keeper(a);
  type("for one");
  show(b);
  assert.equal(ta.value, "");
  type("for two");
  draft.leave(); ta.value = ""; // another open resets the field
  show(a);
  assert.equal(ta.value, "for one");
  a.tn = "2"; show(a);
  assert.equal(ta.value, "");
  a.tn = "1"; show(a);
  assert.equal(ta.value, "for one");
});

test("sign out drops every text", () => {
  const a = task("T-1"), { ta, draft, show, type } = keeper(a);
  type("secret");
  draft.clear(); draft.leave(); ta.value = "";
  show(a);
  assert.equal(ta.value, "");
});

test("a text typed for another question is stale until it is edited", () => {
  const a = task("T-1", "1", "q1"), { draft, type } = keeper(a);
  type("yes");
  assert.equal(draft.stale(), false);
  a.question = "q2";
  assert.equal(draft.stale(), true);
  draft.typed();
  assert.equal(draft.stale(), false);
  a.question = null; // no question waits: a plain prompt
  assert.equal(draft.stale(), false);
});

test("a text typed before the task was read is not stale", () => {
  const a = task("T-1", null), { draft, type } = keeper(a);
  delete a.question; // the page has not read the task yet
  type("hello");
  a.question = "q1";
  assert.equal(draft.stale(), false);
});

test("a text moves with the view while its terminal was not known, or when it closed", () => {
  const a = task("T-1", null), { S, ta, show, type } = keeper(a);
  type("early");
  a.tn = "2"; show(a);
  assert.equal(ta.value, "early");
  a.tn = "1"; show(a); // a tap on another terminal: it has its own text
  assert.equal(ta.value, "");
  type("on one");
  a.tn = "2"; show(a);
  S.hold = { from: "Review" }; // terminal 2 closed: nothing typed on either is lost
  a.tn = "1"; show(a);
  assert.equal(ta.value, "early\non one");
  a.tn = "2"; S.hold = null; show(a);
  assert.equal(ta.value, "");
});

test("a chip answer is not kept, and a sent text is dropped", () => {
  const a = task("T-1"), b = task("T-2"), { S, ta, draft, show, type } = keeper(a);
  S.chip = { v: "1" }; ta.value = "1"; draft.typed();
  show(b); show(a);
  assert.equal(ta.value, "");
  type("go on ");
  const under = draft.names();
  show(b); // the reply is still on its way
  assert.equal(draft.sent(under, "go on"), false);
  show(a);
  assert.equal(ta.value, "");
});

test("a sent text is dropped also when its terminal became known or closed during the send", () => {
  for (const [from, to, closed] of [[null, "1", false], ["2", "1", true]]) {
    const a = task("T-1", from), b = task("T-2"), { S, ta, draft, show, type } = keeper(a);
    type("go on");
    const under = draft.names();
    if (closed) S.hold = { from: "Review" };
    a.tn = to; show(a); // the reply is still on its way
    assert.equal(ta.value, "go on");
    assert.equal(draft.sent(under, "go on"), true);
    assert.equal(ta.value, "");
    S.hold = null; show(b); show(a);
    assert.equal(ta.value, "");
    a.tn = from; show(a);
    assert.equal(ta.value, "");
  }
});

test("a move onto a terminal with its own text keeps only that text after the send", () => {
  const a = task("T-1", "1"), { S, ta, draft, show, type } = keeper(a);
  type("own");
  a.tn = "2"; show(a);
  type("go on");
  const under = draft.names();
  S.hold = { from: "Review" }; a.tn = "1"; show(a);
  assert.equal(draft.sent(under, "go on"), true);
  assert.equal(ta.value, "own");
});

test("a question of another terminal does not hold the text of this one", () => {
  let waits = false;
  const a = task("T-1", "1", null), { draft, type } = keeper(a, () => waits);
  type("do this next");
  a.question = "q1"; // the agent in terminal 2 asks
  assert.equal(draft.stale(), false);
  waits = true; // now the terminal on screen waits
  assert.equal(draft.stale(), true);
});

test("a text typed for an older wait of an agent on no stage is stale", () => {
  const a = task("T-1", "2"), { draft, type } = keeper(a);
  type("my old text");
  a.wait = 1; // the agent asks
  assert.equal(draft.stale(), true);
  draft.typed();
  assert.equal(draft.stale(), false);
  a.question = "q1"; // the agent of the stage asks in terminal 1: not the question of this one
  assert.equal(draft.stale(), false);
  a.wait = 2;
  assert.equal(draft.stale(), true);
});

// One open task that just left the list, and what the page does with it.
function left(answer, depth = 1) {
  const cur = task("T-1"), byMap = new Map(), calls = [];
  const S = { cur, depth, ep: 1, vis: 1 };
  const run = watch({
    S, byMap, down: (r) => r.status === 0, unauth: () => calls.push("unauth"), drop: () => calls.push("drop"),
    show: () => calls.push("show"), reopen: (t) => calls.push("reopen " + t.id),
    api: async () => answer,
  });
  return { S, cur, byMap, calls, run: async () => { run(); await new Promise((ok) => setImmediate(ok)); } };
}

test("a task that is done or cancelled keeps its view, with the word and the summary", async () => {
  for (const [state, word] of [["done", "Done"], ["cancelled", "Cancelled"]]) {
    const t = left({ status: 200, ok: true, j: { state, summary: "Added it.", files: [], pr: { state: "merged" } } });
    t.cur.pr = { state: "open" };
    await t.run();
    assert.equal(t.cur.pr.state, "merged");
    assert.deepEqual(t.calls, ["show"]);
    assert.equal(t.cur.label, word);
    assert.equal(t.cur.ended, word);
    assert.equal(t.cur.summary, "Added it.");
    await t.run(); // the next poll asks nothing
    assert.deepEqual(t.calls, ["show"]);
  }
});

test("a task read that says done ends the view and leaves no terminal to pick", () => {
  const S = { hold: { from: "Review" } }, t = { ...task("T-1"), term: ["last line"], terms: [{ name: "1" }] };
  assert.equal(end(S, t, { state: "running" }), false);
  assert.equal(t.terms.length, 1);
  assert.equal(end(S, t, { state: "done", summary: "Added it.", updatedAt: "2026-12-15T10:00:05Z" }), true);
  assert.deepEqual([t.ended, t.terms, t.tn, t.term, S.hold], ["Done", [], "1", ["last line"], null]);
});

test("a list row from before the end is dropped, a newer one opens the task again", () => {
  const t = task("T-1"), byMap = new Map([["T-1", t]]);
  end({}, t, { state: "done", updatedAt: "2026-12-15T10:00:05Z" });
  const old = { id: "T-1", updatedAt: "2026-12-15T10:00:00Z" }, other = { id: "T-2" };
  assert.deepEqual(current(byMap, [old, other]), [other]);
  assert.equal(byMap.get("T-1"), t);
  const reopened = { id: "T-1", updatedAt: "2026-12-15T10:01:00Z" };
  assert.deepEqual(current(byMap, [reopened]), [reopened]);
  assert.equal(byMap.has("T-1"), false);
});

test("a deleted task, or one with no workspace, goes back to the list", async () => {
  for (const answer of [{ status: 404, ok: false, j: null }, { status: 200, ok: true, j: { state: "idle" } }]) {
    const t = left(answer);
    await t.run();
    assert.deepEqual(t.calls, ["drop"]);
  }
});

test("an unreachable Mac keeps the view; a closed one is dropped; a task that came back opens again", async () => {
  const away = left({ status: 0, j: null });
  await away.run();
  assert.deepEqual(away.calls, []);
  const closed = left({ status: 200, ok: true, j: { state: "done" } }, 0);
  await closed.run();
  assert.deepEqual(closed.calls, ["drop"]);
  const back = left(null);
  back.byMap.set("T-1", task("T-1"));
  await back.run();
  assert.deepEqual(back.calls, ["reopen T-1"]);
});
