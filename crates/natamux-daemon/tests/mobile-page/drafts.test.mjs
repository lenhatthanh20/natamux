// The unsent reply of each task and terminal (reply.js), and the open task that leaves the list (ended.js).
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { test } from "node:test";

globalThis.matchMedia = () => ({ matches: false });
const require = createRequire(import.meta.url);
const { draftKeeper } = require("../../src/mobile/page/reply.js");
const { watch } = require("../../src/mobile/page/ended.js");

const task = (id, tn = "1", question = null) => ({ id, tn, question });
function keeper(first) {
  const S = { cur: first, hold: null, chip: null }, ta = { value: "" }, draft = draftKeeper({ S, ta });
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
  const at = draft.at();
  show(b); // the reply is still on its way
  draft.sent(at, "go on");
  show(a);
  assert.equal(ta.value, "");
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
    const t = left({ status: 200, ok: true, j: { state, summary: "Added it.", files: [] } });
    await t.run();
    assert.deepEqual(t.calls, ["show"]);
    assert.equal(t.cur.label, word);
    assert.equal(t.cur.ended, word);
    assert.equal(t.cur.summary, "Added it.");
    await t.run(); // the next poll asks nothing
    assert.deepEqual(t.calls, ["show"]);
  }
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
