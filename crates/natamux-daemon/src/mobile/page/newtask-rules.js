"use strict";
// Pure rules of the New task form, ported from the desktop Start a task dialog
// (natamux-app/src/workspaces/new_workspace_rules.rs) so the phone sends the same body. No DOM.
(() => {
const MB = 1000000;
const MAX_FILES = 20, MAX_FILE = 20 * MB, MAX_TOTAL = 50 * MB;
const MAX_NOTES = 20000, MAX_TITLE = 400;
const MODEL_NAME_ERROR = "Model names use letters, digits and . _ - : / @ [ ] only";
const AGENT_SKILL = "skill:";

// A source of the project settings ({ type, name }), or the agent skill, picked in the form.
const manual = () => ({ key: "manual", kind: "manual", name: "", agentSkill: false });
function project(source) {
  const name = source.name || "";
  return { key: source.name ? `${source.type}:${name}` : source.type, kind: source.type, name, agentSkill: false };
}
const agentSkill = () => ({ key: AGENT_SKILL, kind: "skill", name: "", agentSkill: true });

// The "Context from" choices: the project's (My notes alone until its settings load), then An agent
// skill when the agents have a skill.
function sourceChoices(sources, hasSkills) {
  const list = Array.isArray(sources) ? sources.filter((s) => s && typeof s.type === "string").map(project) : [manual()];
  if (hasSkills) list.push(agentSkill());
  return list;
}
// Another project may not offer the source picked in the first one: then My notes.
const pickSource = (choices, key) => choices.find((c) => c.key === key) || manual();

function sourceLabel(c) {
  if (c.agentSkill) return "An agent skill";
  return { manual: "My notes", "github-issue": "A GitHub issue" }[c.kind]
    || (c.kind === "skill" ? `${c.name} (skill)` : c.kind === "mcp" ? `${c.name} (MCP server)` : c.kind);
}
// The skill a source runs. An agent skill runs the one picked, when there is one.
const skillOf = (c, skill) => (!c.agentSkill ? c.name : skill || "picked");
function contextHint(c, skill) {
  const reads = c.kind === "github-issue" ? "reads the issue (its title, text, labels and comments) and the files"
    : c.kind === "skill" ? `runs the ${skillOf(c, skill)} skill on the reference, and reads what it finds and the files`
      : c.kind === "mcp" ? `asks the ${c.name} MCP server about the reference, and reads what it finds and the files`
        : "reads the title, the notes and the files";
  return `The agent ${reads} as the task's context.`;
}
function refHint(c, skill) {
  if (c.kind === "github-issue") return "The issue number, such as #42, or its address. Natamux reads the issue from GitHub.";
  if (c.agentSkill) return `The key or address of the record. The ${skillOf(c, skill)} skill reads it.`;
  if (c.kind === "skill") return `The key or address of the ticket. The ${c.name} skill reads it.`;
  if (c.kind === "mcp") return `The key or address of the ticket. The agent reads it through the ${c.name} MCP server.`;
  return "";
}
// The daemon runs the source with this name, not the first one of its type.
function context(c, reference, skill) {
  const ref = reference.trim();
  if (c.agentSkill) return { source: "skill", skill, ref };
  return c.name ? { source: c.kind, name: c.name, ref } : { source: c.kind, ref };
}

const isModelName = (m) => m.length > 0 && m.length <= 100 && !m.startsWith("-") && /^[A-Za-z0-9._\-:/@[\]]+$/.test(m);
const modelError = (model) => { const m = model.trim(); return m && !isModelName(m) ? MODEL_NAME_ERROR : null; };
const MODEL_EXAMPLE = { codex: "gpt-5-codex", gemini: "gemini-2.5-pro", copilot: "gpt-5", cursor: "sonnet-4",
  opencode: "anthropic/claude-sonnet-4-5", qwen: "qwen3-coder-plus", kimi: "kimi-k2", muse: "muse-spark-1.2" };
const modelHint = (base) => `Agent default (e.g. ${MODEL_EXAMPLE[base] || "sonnet"})`;

// Why Start task is off, if it is (`blocked_reason`, then `create_blocked_reason`). The phone never
// shows the trust dialog, so an untrusted project blocks first.
function blockedReason(form, c, trusted) {
  if (trusted === false) return "Approve this project on the Mac first";
  if (form.singleAgent && !form.agent) return "Choose an agent for this task flow";
  const bad = modelError(form.model);
  if (bad) return bad;
  const title = form.title.trim();
  if (!title) return "Enter a title";
  // `length`, not code points: the daemon counts a title in UTF-16 units.
  if (title.length > MAX_TITLE) return `The title is too long: ${title.length} / ${MAX_TITLE}`;
  if (c.agentSkill && !form.skill) return "Pick a skill";
  if (c.kind !== "manual" && !form.reference.trim()) return "Enter the reference of the context";
  if (c.agentSkill && !form.agent) return "Pick an agent to run the skill";
  return null;
}

// One label in its normal form: trimmed, lower case, one space between words; no empty or repeated label.
function normaliseLabels(raw) {
  const out = [];
  for (const each of raw) {
    const name = String(each).split(/\s+/).filter(Boolean).join(" ").toLowerCase();
    if (name && !out.includes(name)) out.push(name);
  }
  return out;
}

// The labels plus one typed name, like the desktop add_label: kept as they are when the name is empty,
// already there, or past the limit, so a label typed without Enter is still sent.
function addLabel(chosen, typed, max = 10) {
  const [name] = normaliseLabels([typed]);
  return name && !chosen.includes(name) && chosen.length < max ? [...chosen, name] : chosen;
}

// `splitTaskId`: "ABC-12: Fix it" picks the id ABC-12, in capitals.
function splitTaskId(title) {
  const t = title.trim(), m = /^([A-Za-z]+-\d+)(?:\s*:|\s)\s*(.*)$/.exec(t);
  if (!m || !m[2] || /[\n\r\u2028\u2029]/.test(m[2])) return { id: null, rest: t };
  return { id: m[1].toUpperCase(), rest: m[2] };
}
function slugify(text) {
  let slug = "";
  for (const c of text.toLowerCase()) {
    if (/[a-z0-9]/.test(c)) slug += c; else if (!slug.endsWith("-")) slug += "-";
  }
  slug = slug.replace(/^-+|-+$/g, "").slice(0, 40).replace(/-+$/, "");
  return slug || "task";
}
function branchNameFrom(pattern, projectName, id, title) {
  if (!pattern) return `${slugify(projectName)}/${id.toLowerCase()}-${slugify(title)}`;
  return pattern.split("{project}").join(slugify(projectName)).split("{id}").join(id).split("{slug}").join(slugify(title));
}
// The branch the field shows while the user has not edited it; null without a key at the start
// of the title, as the task id is not known yet.
function prefillBranch(pattern, projectName, title) {
  const { id, rest } = splitTaskId(title);
  return id ? branchNameFrom(pattern, projectName, id, rest) : null;
}
// The placeholder of the branch field: the pattern the daemon fills in.
const branchPattern = (pattern) => pattern || "{project}/{id}-{slug}";
// Where the workspace starts when no base is sent: the default branch, else the checkout's.
const startBranch = (list) => (list ? list.defaultBranch || list.current || null : null);

// The body of `POST /workspaces` (`new_workspace_input`). Only notes typed by hand are the task's
// context; another source brings its own. Keys in the desktop order.
function newWorkspaceBody(form, c, attachments) {
  const worktree = !form.noWorktree, manualNotes = c.kind === "manual";
  const body = { title: form.title.trim(), repo: form.repo };
  if (worktree && form.base) body.base = form.base;
  if (worktree && form.branch.trim()) body.branch = form.branch.trim();
  if (form.agent) body.agent = form.agent;
  if (form.agent && form.model.trim()) body.model = form.model.trim();
  if (form.singleAgent) body.mode = "single-agent";
  if (manualNotes && form.notes.trim()) body.prompt = form.notes.trim();
  if (!manualNotes) body.context = context(c, form.reference, form.skill);
  if (attachments && attachments.length) body.attachments = attachments;
  if (form.noWorktree) body.worktree = false;
  const labels = normaliseLabels(form.labels);
  if (labels.length) body.labels = labels;
  return body;
}

// The toast once the daemon made the task: only a worktree has something to prepare.
const madeToast = (id, worktree) => (worktree === false ? `${id} is started in the main checkout.` : `${id} is being prepared.`);
const startLabel = (busy) => (busy ? "Starting the task" : "Start task");

// Why these files ({ name, size }) cannot all go with one new task, with core's words; null when they can.
function limitError(files) {
  let total = 0;
  for (let i = 0; i < files.length; i++) {
    const { name, size } = files[i];
    if (size > MAX_FILE) return `${name} is larger than ${MAX_FILE / MB} MB, the most for one file`;
    if (i >= MAX_FILES) return `${name} is not attached: a task takes at most ${MAX_FILES} files`;
    if (total + size > MAX_TOTAL) return `${name} is not attached: the files of a task take at most ${MAX_TOTAL / MB} MB together`;
    total += size;
  }
  return null;
}
// `fitAttachments`: the added files that fit next to the ones already picked, and the reasons for the others.
function fitFiles(current, added) {
  const sized = current.map((f) => ({ name: f.name, size: f.size })), kept = [], refused = [];
  for (const f of added) {
    sized.push({ name: f.name, size: f.size });
    const why = limitError(sized);
    if (why) { sized.pop(); refused.push(why); } else kept.push(f);
  }
  return { kept, refused };
}
function formatBytes(n) {
  if (n < 1000) return `${n} B`;
  if (n < 100000) return `${(n / 1000).toFixed(1)} KB`;
  if (n < MB) return `${Math.floor(n / 1000)} KB`;
  return `${(n / MB).toFixed(1)} MB`;
}

const api = {
  MAX_NOTES, MAX_TITLE, sourceChoices, pickSource, sourceLabel, contextHint, refHint, context, modelError, modelHint,
  blockedReason, normaliseLabels, addLabel, splitTaskId, slugify, branchNameFrom, prefillBranch, branchPattern, startBranch,
  newWorkspaceBody, madeToast, startLabel, limitError, fitFiles, formatBytes,
};
if (typeof module !== "undefined") module.exports = api;
else window.NxNewRules = api;
})();
