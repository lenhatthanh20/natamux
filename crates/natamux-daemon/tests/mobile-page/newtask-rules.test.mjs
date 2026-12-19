// The New task rules send what the desktop Start a task dialog sends (new_workspace_rules.rs).
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";

const R = createRequire(import.meta.url)("../../src/mobile/page/newtask-rules.js");

const form = (over = {}) => ({
  title: "Fix it", repo: "default", base: "", branch: "", agent: "claude-code", singleAgent: false, notes: "",
  reference: "", skill: "", noWorktree: false, model: "", labels: [], ...over,
});
const MANUAL = R.sourceChoices(null, false)[0];
const SOURCES = [{ type: "manual" }, { type: "github-issue" }, { type: "skill", name: "jira" }, { type: "mcp", name: "linear" }];

test("context choices: My notes until the settings load, then the project's, then An agent skill", () => {
  assert.deepEqual(R.sourceChoices(null, false).map(R.sourceLabel), ["My notes"]);
  const all = R.sourceChoices(SOURCES, true);
  assert.deepEqual(all.map(R.sourceLabel),
    ["My notes", "A GitHub issue", "jira (skill)", "linear (MCP server)", "An agent skill"]);
  assert.equal(R.pickSource(all, "skill:jira").name, "jira");
  assert.equal(R.pickSource(R.sourceChoices(null, false), "skill:jira").kind, "manual");
  assert.equal(R.contextHint(MANUAL, ""), "The agent reads the title, the notes and the files as the task's context.");
  assert.equal(R.refHint(all[4], ""), "The key or address of the record. The picked skill reads it.");
  assert.equal(R.refHint(all[3], ""),
    "The key or address of the ticket. The agent reads it through the linear MCP server.");
});

test("the body follows new_workspace_input", () => {
  assert.deepEqual(R.newWorkspaceBody(form({ notes: "  n  ", labels: [" UI ", "ui", "Bug"] }), MANUAL, []), {
    title: "Fix it", repo: "default", agent: "claude-code", prompt: "n", labels: ["ui", "bug"],
  });
  const full = R.newWorkspaceBody(form({
    title: " T ", base: "dev", branch: " a/b ", model: " opus ", singleAgent: true, notes: "kept out",
    reference: " #42 ",
  }), R.sourceChoices(SOURCES, false)[1], [{ name: "a.txt", data: "YQ==" }]);
  assert.deepEqual(full, {
    title: "T", repo: "default", base: "dev", branch: "a/b", agent: "claude-code", model: "opus",
    mode: "single-agent", context: { source: "github-issue", ref: "#42" }, attachments: [{ name: "a.txt", data: "YQ==" }],
  });
  // No worktree: no base or branch, and worktree false. No agent: no model.
  const off = R.newWorkspaceBody(form({ base: "dev", branch: "x", noWorktree: true, agent: "", model: "opus" }), MANUAL, []);
  assert.deepEqual(off, { title: "Fix it", repo: "default", worktree: false });
  const skill = R.sourceChoices(SOURCES, true);
  assert.deepEqual(R.newWorkspaceBody(form({ reference: "K-1", skill: "review" }), skill[4], []).context,
    { source: "skill", skill: "review", ref: "K-1" });
  assert.deepEqual(R.newWorkspaceBody(form({ reference: "K-1" }), skill[2], []).context,
    { source: "skill", name: "jira", ref: "K-1" });
});

test("Start is off with the desktop reasons", () => {
  const all = R.sourceChoices(SOURCES, true), why = (f, c = MANUAL, t = true) => R.blockedReason(form(f), c, t);
  assert.equal(why({}), null);
  assert.equal(why({ title: "  " }), "Enter a title");
  assert.equal(why({}, all[1]), "Enter the reference of the context");
  assert.equal(why({ reference: "x" }, all[4]), "Pick a skill");
  assert.equal(why({ reference: "x", skill: "s", agent: "" }, all[4]), "Pick an agent to run the skill");
  assert.equal(why({ singleAgent: true, agent: "" }), "Choose an agent for this task flow");
  assert.equal(why({ model: "a b" }), "Model names use letters, digits and . _ - : / @ [ ] only");
  assert.equal(why({}, MANUAL, false), "Approve this project on the Mac first");
});

test("the branch follows the title only when it starts with a task id", () => {
  assert.equal(R.prefillBranch(null, "Natamux App", "Fix it"), null);
  assert.equal(R.prefillBranch(null, "Natamux App", "abc-12: Fix the bug!"), "natamux-app/abc-12-fix-the-bug");
  assert.equal(R.prefillBranch("{id}/{slug}", "x", "T-9 Make it"), "T-9/make-it");
  assert.equal(R.prefillBranch(null, "x", "T-9:"), null);
  assert.equal(R.branchPattern(null), "{project}/{id}-{slug}");
  assert.equal(R.slugify("日本語"), "task");
  assert.equal(R.startBranch({ branches: ["main"], current: "dev", defaultBranch: null }), "dev");
});

test("files over a limit are refused with core's words", () => {
  const MB = 1000000, f = (name, size) => ({ name, size });
  const big = R.fitFiles([], [f("a", 21 * MB), f("b", 1)]);
  assert.deepEqual(big.kept.map((x) => x.name), ["b"]);
  assert.deepEqual(big.refused, ["a is larger than 20 MB, the most for one file"]);
  const twenty = Array.from({ length: 20 }, (_, i) => f(`f${i}`, 1));
  assert.deepEqual(R.fitFiles(twenty, [f("x", 1)]).refused, ["x is not attached: a task takes at most 20 files"]);
  const total = R.fitFiles([f("a", 20 * MB), f("b", 20 * MB)], [f("c", 11 * MB), f("d", 10 * MB)]);
  assert.deepEqual(total.kept.map((x) => x.name), ["d"]);
  assert.deepEqual(total.refused, ["c is not attached: the files of a task take at most 50 MB together"]);
  assert.equal(R.formatBytes(412000), "412 KB");
  assert.equal(R.formatBytes(12400), "12.4 KB");
  assert.equal(R.formatBytes(2400000), "2.4 MB");
});

test("toast and button words", () => {
  assert.equal(R.madeToast("T-7", undefined), "T-7 is being prepared.");
  assert.equal(R.madeToast("T-7", false), "T-7 is started in the main checkout.");
  assert.equal(R.startLabel(true), "Starting the task");
  assert.equal(R.modelHint("codex"), "Agent default (e.g. gpt-5-codex)");
  assert.equal(R.modelHint("review-bot"), "Agent default (e.g. sonnet)");
});

test("addLabel: a typed label joins like the desktop add_label (normalised, no repeat, at most 10)", () => {
  assert.deepEqual(R.addLabel(["ui"], "  Bug   Fix "), ["ui", "bug fix"]);
  assert.deepEqual(R.addLabel(["ui"], "UI"), ["ui"]);
  assert.deepEqual(R.addLabel(["ui"], "   "), ["ui"]);
  const ten = Array.from({ length: 10 }, (_, i) => `l${i}`);
  assert.deepEqual(R.addLabel(ten, "more"), ten);
});
