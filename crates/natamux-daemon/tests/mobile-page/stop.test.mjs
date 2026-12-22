// Tests of stop.js, the Stop button of the phone's task page. They run in CI only:
// node --test crates/natamux-daemon/tests/mobile-page/*.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";

const { look, SLOW_MS } = createRequire(import.meta.url)("../../src/mobile/page/stop.js");
const codex = { name: "1", stage: "implement", agent: "codex", group: "working", stop: true };

test("look: only a terminal the Mac can stop has the button", () => {
  assert.equal(look(null, null, 0), "off");
  assert.equal(look({ ...codex, stop: undefined }, null, 0), "off");
  assert.equal(look(codex, null, 0), "on");
});

test("look: after the Esc the button waits for the hook, then comes back", () => {
  const sent = { tn: "1", at: 1000 };
  assert.equal(look(codex, sent, 1000 + SLOW_MS - 1), "busy");
  assert.equal(look(codex, sent, 1000 + SLOW_MS), "late");
  // The hook came: the Mac no longer offers the stop.
  assert.equal(look({ ...codex, stop: undefined }, sent, 2000), "off");
  // Another terminal has a turn of its own.
  assert.equal(look({ ...codex, name: "2" }, sent, 2000), "on");
});
