// The questions of subtasks to their parent and the subtasks under their parent on the phone page,
// checked by scripts/mobile-shots.mjs (CI only).
import path from "node:path";

export const QUESTION_FILES = {
  "/questions.js": ["questions.js", "text/javascript; charset=utf-8"],
  "/questions.css": ["questions.css", "text/css; charset=utf-8"],
};
// Test hooks: every answer sent, and the refusal of the next ones.
const hooks = { sent: [], late: false, net: false };

export async function questionRoute(req, parts, { json, readBody }) {
  if (req.method !== "POST" || parts[2] !== "answers") return false;
  if (hooks.net) return req.socket.destroy(), true;
  hooks.sent.push({ parent: parts[1], ...JSON.parse((await readBody(req)) || "{}") });
  if (!hooks.late) return json(200, { ok: true }), true;
  return json(409, { error: "answered", by: "parent", at: new Date(Date.now() - 61000).toISOString(), answer: "Drop them." }), true;
}

const SHORT = "Keep the old CSV columns, or drop them?";
const LONG = "The old export has 23 columns and the new one has 14. Two partner scripts still read nine of the old ones: "
  + "region_code, old_sku, tax_band, ship_zone and five more. Keep all nine at the end of the file, keep only the four that "
  + "I name here, or drop them all and tell the partners?";
const SUBS = [
  { id: "T-0501", title: "Write the new CSV format", state: "done", stage: "review", pr: "PR #851 open",
    note: "The new format has 14 columns and tests." },
  { id: "T-0502", title: "Write very large exports to disk in parts, so a report with a million orders does not run out of memory",
    state: "running", stage: "implement", pr: null, note: null },
  { id: "T-0503", title: "Map the old columns", state: "idle", stage: "implement", pr: null, note: null },
  { id: "T-0504", title: "Test each time zone", state: "failed", stage: "implement", pr: null,
    note: "Plan limit reached. It resets at 15:00." },
  { id: "T-0505", title: "Update the export guide", state: "ready", stage: "spec", pr: null, note: "Waits for T-0502 to be done" },
];
const row = (id, title, state, group, more = {}) => ({ id, title, project: "shop", stage: "implement", state, group,
  waits: null, parentId: null, since: "-5s", createdAt: "-9000s", updatedAt: "-5s", ...more });
const family = (text, asks = true) => () => ({
  tasks: [
    row("T-0500", "Rework the orders export", "running", "working", { subtasks: SUBS }),
    row("T-0503", SUBS[2].title, "idle", "idle", { parentId: "T-0500" }),
    row("T-0504", SUBS[3].title, "failed", "needs-you", { parentId: "T-0500" }),
  ],
  questions: asks ? [{ id: "T-0503/q1", task: "T-0503", parent: "T-0500", title: SUBS[2].title, stage: "implement", text,
    at: new Date(Date.now() - 725000).toISOString() }] : [],
});
const look = (page) => page.evaluate(() => {
  const q = (s) => document.querySelector(s), text = (s) => (q(s) ? q(s).textContent : null), sec = q("#q-sec");
  const box = (s) => { const r = q(s).getBoundingClientRect(); return [r.left, r.top, r.width, r.height].map(Math.round); };
  return {
    hidden: sec.hidden, count: text("#q-sec .q-n"), head: q("#hl").getAttribute("aria-label"), wait: text(".q-li .wait"),
    text: text(".q-text"), note: text(".q-note"), late: text(".q-late"), closed: text(".q-closed"),
    value: q(".q-li textarea") && q(".q-li textarea").value, off: q(".q-li .send") && q(".q-li .send").disabled,
    kids: [...document.querySelectorAll(".kids li")].map((li) => li.textContent),
    rows: [...document.querySelectorAll("#list-secs .row-li")].map((li) => li.dataset.id), done: text(".k-done"),
    wide: document.documentElement.scrollWidth > innerWidth, send: sec.hidden || !q(".q-li .send") ? null : box(".q-li .send"),
  };
});

export async function questionChecks({ inState, check, settle, OUT, setPatch }) {
  const shot = (page, name) => page.screenshot({ path: path.join(OUT, `${name}.png`) });
  await inState("list", {}, async (page) => {
    const a = await look(page);
    check("Q1", "no question: the block is hidden and the list is as before", a.hidden && a.kids.length === 0, JSON.stringify(a));
  });
  for (const scheme of ["light", "dark"]) {
    setPatch(family(SHORT));
    await inState("list", { scheme }, async (page) => {
      const a = await look(page);
      await shot(page, `${scheme}-questions-list`);
      await page.fill(".q-li textarea", "Keep them");
      await page.waitForTimeout(5600); // a poll keeps the draft and its place
      const b = await look(page);
      await shot(page, `${scheme}-questions-draft`);
      if (scheme === "light") {
        check("Q2", "a question shows its subtask, age, text and answer row, and counts in the head", !a.hidden && a.count === "1"
          && a.head === "2 need you" && a.wait === "12 m" && a.text === SHORT && a.off
          && a.note === "T-0503 gets your answer, and T-0500 is told." && a.send[2] === 40 && !a.wide, JSON.stringify(a));
        const chips = await page.locator(".row-meta .stage").allTextContents();
        check("Q12", "a stage id shows as a name in the row, as in the question", chips.length > 0
          && chips.every((name) => name === "Implement"), chips.join());
        check("Q3", "the subtasks are listed under their parent only", a.rows.join() === "T-0500" && a.done === "1 of 5 done"
          && a.kids.length === 5 && a.kids[0].includes("T-0501 · PR #851 open · The new format has 14 columns and tests.")
          && a.kids[2].includes("Asks 12 m") && a.kids[2].includes("T-0503 · Implement · Idle")
          && a.kids[3].includes("Plan limit reached."), JSON.stringify([a.rows, a.done, a.kids]));
        check("Q4", "a poll keeps the draft", b.value === "Keep them" && !b.off, JSON.stringify(b));
      }
      hooks.late = true;
      await page.click(".q-li .send");
      await page.waitForSelector(".q-late");
      await settle(page, 400);
      const c = await look(page);
      await shot(page, `${scheme}-questions-late`);
      hooks.late = false;
      if (scheme !== "light") return;
      check("Q5", "a late answer is refused, says who was first and keeps the text", c.closed === "Closed" && c.count === "0"
        && c.late.includes("Too late. Nothing was sent.") && c.late.includes("T-0500 answered 1 min ago: “Drop them.”")
        && c.value === "Keep them" && c.off && c.note === "This question is closed." && c.head === "1 needs you", JSON.stringify(c));
      setPatch(family(SHORT, false));
      await page.click(".q-late button");
      check("Q6", "Close ends the card", (await look(page)).hidden);
    });
    setPatch(family(LONG));
    await inState("list", { scheme, width: 360 }, async (page) => {
      await shot(page, `${scheme}-360-questions-long`);
      const a = await look(page);
      if (scheme === "light") check("Q7", "a long question shows whole at 360 px", a.text === LONG && !a.wide, JSON.stringify(a));
    });
  }
  setPatch(family(SHORT));
  await inState("list", {}, async (page) => {
    hooks.sent = [];
    hooks.net = true;
    await page.fill(".q-li textarea", "Drop them.");
    await page.click(".q-li .send");
    await page.waitForSelector(".q-li[data-err]");
    const a = await look(page);
    hooks.net = false;
    await page.click(".q-li .send");
    await page.waitForFunction(() => document.querySelector("#q-sec").hidden, null, { timeout: 4000 });
    check("Q8", "a failed send keeps the text; the next one answers in the parent's place", a.value === "Drop them."
      && JSON.stringify(hooks.sent) === JSON.stringify([{ parent: "T-0500", question: "T-0503/q1", text: "Drop them." }]),
    JSON.stringify([a, hooks.sent]));
    // An older poll that still lists the question does not bring it back.
    await page.waitForTimeout(5600);
    check("Q9", "an answered question does not come back", (await look(page)).hidden);
  });
  await inState("list", {}, async (page) => {
    await page.fill(".q-li textarea", "Keep them");
    setPatch(family(SHORT, false));
    await page.waitForSelector(".q-late", { timeout: 8000 });
    const a = await look(page);
    check("Q10", "a question answered elsewhere closes and keeps the draft", a.value === "Keep them" && a.off
      && a.late.includes("Nothing was sent."), JSON.stringify(a));
    await page.click('.kids li[data-task="T-0503"] .kid');
    await page.waitForFunction(() => document.querySelector("[data-view=task]").dataset.pos === "front");
    check("Q11", "a tap on a subtask opens it", (await page.evaluate(() => document.querySelector("#f-id").textContent)) === "T-0503");
  });
  const LONG_WHY = "No route to the model at https://models.example.com/v1/" + "very-long-path-".repeat(8);
  setPatch(() => ({ questions: [], tasks: [
    row("T-0600", "Fix login timeout", "failed", "needs-you", { reason: "sign-in failed" }),
    row("T-0601", "Add a rate limit", "failed", "needs-you", { reason: LONG_WHY }),
    row("T-0602", "Dark mode", "failed", "needs-you", { reason: null }),
  ] }));
  for (const [scheme, width] of [["light", 390], ["dark", 390], ["light", 360], ["dark", 360]]) {
    await inState("list", { scheme, width }, async (page) => {
      await shot(page, `${scheme}-${width}-failed-reason`);
      const a = await page.evaluate(() => {
        const why = (id) => document.querySelector(`li[data-id="${id}"] .row-why`);
        return {
          one: why("T-0600") && why("T-0600").textContent, none: why("T-0602"), lines: why("T-0601").getBoundingClientRect().height / 17,
          say: document.querySelector('li[data-id="T-0600"] .row').getAttribute("aria-label"),
          wide: document.documentElement.scrollWidth > innerWidth,
        };
      });
      check("Q13", `a failed task says why in its row, two lines at most (${scheme}, ${width} px)`, a.one === "Failed: sign-in failed"
        && a.none === null && a.lines < 2.5 && a.say.endsWith(", failed: sign-in failed") && !a.wide, JSON.stringify(a));
    });
  }
  setPatch(null);
}
