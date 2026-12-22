// Tests of pr.js, the pull request chip of the phone page. They run in CI only:
// node --test crates/natamux-daemon/tests/mobile-page/
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";

const { chip } = createRequire(import.meta.url)("../../src/mobile/page/pr.js");
const url = "https://github.com/o/r/pull/851";
const pr = (state, checks) => ({ number: 851, url, state, checks });

test("chip: the words for the state and the checks", () => {
  const words = [
    [pr("open", "failing"), "PR #851, checks failed", "failing"],
    [pr("open", "passing"), "PR #851, checks passed", "passing"],
    [pr("open", "pending"), "PR #851, checks running", "pending"],
    [pr("open", "none"), "PR #851 open", "none"],
    [pr("draft", "failing"), "PR #851 draft, checks failed", "failing"],
    [pr("merged", "failing"), "PR #851 merged", "none"],
    [pr("closed", "pending"), "PR #851 closed", "none"],
    [pr(null, null), "PR #851", "none"],
  ];
  for (const [given, text, checks] of words) assert.deepEqual(chip(given), { text, href: url, checks });
});

test("chip: a link only for an https address", () => {
  for (const bad of [null, "javascript:alert(1)", "http://github.com/o/r/pull/1", "//github.com/o/r/pull/1"]) {
    assert.equal(chip({ ...pr("open", "none"), url: bad }).href, null, String(bad));
  }
  assert.equal(chip({ number: null, url, state: "open", checks: "none" }).text, "PR open");
  assert.equal(chip(null), null);
});
