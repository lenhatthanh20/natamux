import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { test } from "node:test";

globalThis.NxTerm = {};
globalThis.NxMotion = {};
globalThis.matchMedia = () => ({ matches: false });
const { lateText } = createRequire(import.meta.url)("../../src/mobile/page/questions.js");

test("lateText: says who answered first, when and what", () => {
  const q = { parent: "T-0500" }, at = new Date(Date.now() - 61000).toISOString();
  assert.equal(lateText(q, { by: "parent", at, answer: "Drop them." }),
    "T-0500 answered 1 min ago: “Drop them.” Your text is still here.");
  assert.equal(lateText(q, { by: "owner", at: new Date().toISOString(), answer: "No" }), "You answered just now: “No” Your text is still here.");
  assert.equal(lateText(q, { by: "terminal", at }), "It was answered in the terminal 1 min ago. Your text is still here.");
  assert.equal(lateText(q, {}), "It was answered already. Your text is still here.");
});
