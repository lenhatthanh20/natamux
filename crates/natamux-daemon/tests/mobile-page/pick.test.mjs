// Tests of the terminal rules of the phone page (pick.js). Run: node --test crates/natamux-daemon/tests/mobile-page/
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";

const P = createRequire(import.meta.url)("../../src/mobile/page/pick.js");
const agent = (name, stage, group = "idle") => ({ name, stage, agent: "claude", group });
const shell = (name) => ({ name, stage: null, agent: null, group: "idle" });

test("clean: keeps checked terminals, by number", () => {
  const list = P.clean([
    { name: "10", stage: "review", agent: "claude", state: "running", group: "working" },
    { name: "2", stage: null, agent: null, group: "odd" },
    { name: "x" }, { name: "0" }, { name: 3 }, null, "1",
  ]);
  assert.deepEqual(list, [
    { name: "2", stage: null, agent: null, group: "idle" },
    { name: "10", stage: "review", agent: "claude", group: "working" },
  ]);
  assert.deepEqual(P.clean(undefined), []);
  assert.deepEqual(P.clean({}), []);
});

test("pick: the agent that needs you, lowest number first", () => {
  const terms = [agent("1", "implement", "working"), agent("3", "review", "needs-you"), agent("2", "spec", "needs-you")];
  assert.equal(P.pick(terms, "Implement"), "2");
});

test("pick: then the agent of the task's stage", () => {
  const terms = [agent("1", "implement"), agent("2", "review", "working"), agent("3", "agent-review")];
  assert.equal(P.pick(terms, "Review"), "2");
  assert.equal(P.pick([agent("1", "implement", "working"), agent("2", "review")], "review"), "2");
});

test("pick: then a working agent, then terminal 1, then the lowest number", () => {
  assert.equal(P.pick([shell("1"), agent("2", "spec"), agent("3", "implement", "working")], "Review"), "3");
  assert.equal(P.pick([shell("1"), agent("2", "spec")], "Review"), "1");
  assert.equal(P.pick([shell("4"), shell("2")], "Review"), "2");
  assert.equal(P.pick([], "Review"), null);
});

test("pick: a shell that is not an agent is never picked for its state", () => {
  const busy = { name: "2", stage: null, agent: null, group: "working" };
  assert.equal(P.pick([agent("1", "implement"), busy], "Spec"), "1");
});

test("order: needs you, working, idle; by number inside a group", () => {
  const terms = [shell("1"), agent("2", "implement", "working"), agent("12", "review", "needs-you"),
    agent("3", "spec", "needs-you"), shell("10")];
  assert.deepEqual(P.order(terms).map((x) => x.name), ["3", "12", "2", "1", "10"]);
});

test("label and aria: the stage for an agent, the number for a shell", () => {
  assert.equal(P.label(agent("1", "implement")), "Implement");
  assert.equal(P.label(agent("2", "agent-review")), "Agent review");
  assert.equal(P.label(shell("3")), "Terminal 3");
  assert.equal(P.label({ name: "4", stage: null, agent: "codex", group: "idle" }), "Terminal 4");
  assert.equal(P.aria(agent("2", "review", "needs-you")), "Review, terminal 2, needs you");
  assert.equal(P.aria(shell("3")), "Terminal 3, idle");
});

test("clean: keeps program null (the Mac cannot tell what runs), drops a known program", () => {
  const list = P.clean([
    { name: "1", stage: null, agent: null, group: "idle", program: null },
    { name: "2", stage: null, agent: null, group: "idle", program: "bash" },
    { name: "3", stage: null, agent: null, group: "idle" },
  ]);
  assert.deepEqual(list, [{ ...shell("1"), program: null }, shell("2"), shell("3")]);
});

test("clean: keeps stop only when it is true", () => {
  const list = P.clean([
    { name: "1", stage: "implement", agent: "codex", group: "working", stop: true },
    { name: "2", stage: "review", agent: "claude", group: "working", stop: false },
    { name: "3", stage: null, agent: null, group: "idle", stop: "yes" },
  ]);
  assert.deepEqual(list, [{ name: "1", stage: "implement", agent: "codex", group: "working", stop: true },
    agent("2", "review", "working"), shell("3")]);
});

// T-0496: which terminals get their input area cut (app.js asks this for the terminal on screen).
test("cuts: an agent or program null cuts; a program name or no field does not", () => {
  const one = (x) => P.clean([{ name: "1", group: "idle", ...x }])[0];
  assert.equal(P.cuts(one({ agent: "claude", stage: "review" })), true);
  assert.equal(P.cuts(one({ agent: "claude", program: "claude" })), true);
  assert.equal(P.cuts(one({ agent: null, program: null })), true);
  assert.equal(P.cuts(one({ agent: null, program: "zsh" })), false);
  assert.equal(P.cuts(one({ agent: null })), false);
  assert.equal(P.cuts(one({ agent: null, program: undefined })), false);
  assert.equal(P.cuts(null), false);
});

// T-0498: a full-screen program's rows are all its own screen.
test("cuts: never on the alternate screen", () => {
  const one = (x) => P.clean([{ name: "1", group: "idle", ...x }])[0];
  for (const x of [one({ agent: "claude", stage: "review" }), one({ agent: null, program: null })]) {
    assert.equal(P.cuts(x, true), false);
    assert.equal(P.cuts(x, false), true);
    assert.equal(P.cuts(x), true);
  }
});

test("clean: keeps wait only when it is a number", () => {
  const list = P.clean([
    { ...agent("1", null, "needs-you"), wait: 7 },
    { ...agent("2", "implement", "needs-you"), wait: null },
    { ...agent("3", null), wait: "7" },
  ]);
  assert.deepEqual(list, [{ ...agent("1", null, "needs-you"), wait: 7 }, agent("2", "implement", "needs-you"), agent("3", null)]);
});
