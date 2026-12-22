// Tests of changes.js, the changed files of the phone's task page. They run in CI only:
// node --test crates/natamux-daemon/tests/mobile-page/
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";

const { read, look } = createRequire(import.meta.url)("../../src/mobile/page/changes.js");
const change = (path, status, added, removed, originalPath = null) => ({ path, status, added, removed, originalPath });
const list = (changes, files = changes.length) => ({ files, added: 340, removed: 80, changes });

test("look: the totals and a row per file, without zeros and unknown counts", () => {
  const v = look(list([change("src/a.rs", "M", 12, 3), change("new.rs", "R", 0, 1, "old.rs"),
    change("logo.png", "U", null, null), change("odd", "?", 1, 0)]));
  assert.deepEqual(v.sum, ["4 files", "+340", "\u221280"]);
  assert.deepEqual(v.rows, [
    { mark: "M", path: "src/a.rs", from: "", added: "+12", removed: "\u22123" },
    { mark: "R", path: "new.rs", from: "old.rs", added: "", removed: "\u22121" },
    { mark: "U", path: "logo.png", from: "", added: "", removed: "" },
    { mark: "M", path: "odd", from: "", added: "+1", removed: "" },
  ]);
  assert.equal(v.note, "");
});

test("look: loading, no files, one file, and more files than the Mac sent", () => {
  assert.equal(look(undefined).note, "Loading...");
  assert.deepEqual(look(list([])), { sum: [], rows: [], note: "No changed files yet" });
  assert.equal(look(list([change("a", "M", 1, 0)])).sum[0], "1 file");
  const cut = look(list([change("a", "M", 1, 0)], 501));
  assert.deepEqual([cut.sum[0], cut.note], ["501 files", "500 more on the Mac"]);
});

test("read: the Mac's own reason for a 409, a retry note for every other failure", () => {
  const good = list([]);
  assert.equal(read({ ok: true, status: 200, j: good }), good);
  assert.equal(look(read({ ok: false, status: 409, j: { message: "T-0001 has no workspace" } })).note, "T-0001 has no workspace");
  for (const r of [{ status: 0, j: null }, { ok: false, status: 500, j: { message: "x" } }, { ok: true, status: 200, j: {} }]) {
    assert.match(look(read(r)).note, /^Could not load the changed files/);
  }
});
