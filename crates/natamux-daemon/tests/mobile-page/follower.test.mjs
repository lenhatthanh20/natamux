// The new-lines pill keeps its count while a question card or the Files tab covers it.
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";

const motion = createRequire(import.meta.url)("../../src/mobile/page/motion.js");

function make(covers) {
  const el = () => ({ dataset: {}, textContent: "", classList: { toggle() {} }, addEventListener() {} });
  const pill = el(), num = el();
  const term = { ...el(), scrollHeight: 1000, scrollTop: 0, clientHeight: 100 };
  const f = motion.follower({ term, pane: el(), pill, num, covers });
  return { f, pill, num };
}

test("a question that appears later hides the pill and keeps the count", () => {
  let covered = false;
  const { f, pill, num } = make(() => covered);
  f.note(3);
  assert.equal(pill.dataset.on, "true");
  covered = true;
  f.sync();
  assert.equal(pill.dataset.on, "false");
  assert.equal(num.textContent, 3);
  covered = false;
  f.sync();
  assert.equal(pill.dataset.on, "true");
});

test("lines that arrive over the Files tab show the pill on return", () => {
  let tab = "files";
  const { f, pill, num } = make(() => tab !== "term");
  f.note(2);
  assert.equal(pill.dataset.on, "false");
  tab = "term";
  f.sync();
  assert.equal(pill.dataset.on, "true");
  assert.equal(num.textContent, 2);
});

test("scrolling re-checks the cover: options reach the pill, the pill hides and keeps the count", () => {
  const on = {};
  const el = () => ({ dataset: {}, textContent: "", classList: { toggle() {} }, addEventListener() {} });
  const term = { ...el(), scrollHeight: 1000, scrollTop: 0, clientHeight: 100,
    addEventListener: (ev, fn) => { on[ev] = fn; } };
  let covered = false;
  const pill = el(), num = el();
  const f = motion.follower({ term, pane: el(), pill, num, covers: () => covered });
  f.note(4);
  assert.equal(pill.dataset.on, "true");
  covered = true; // the card's options scrolled under the pill, a footer still below
  on.scroll();
  assert.equal(pill.dataset.on, "false");
  assert.equal(num.textContent, 4);
  covered = false;
  on.scroll();
  assert.equal(pill.dataset.on, "true");
});
