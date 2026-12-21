// T-0513: the terminal's vertical bar, the theme choice in the This phone sheet, and the list order,
// checked by scripts/mobile-shots.mjs (CI only).
import path from "node:path";

const theme = (page) => page.evaluate(() => ({
  attr: document.documentElement.dataset.theme,
  page: getComputedStyle(document.documentElement).getPropertyValue("--page").trim(),
  scrim: document.querySelector("#scrim").dataset.on,
  checked: [...document.querySelectorAll("#ap-seg [role=radio]")].filter((b) => b.getAttribute("aria-checked") === "true")
    .map((b) => b.dataset.k),
}));
const PAGE = { light: "#ebebec", dark: "#1d1f23" };
const openSheet = async (page) => {
  await page.click("#logout");
  await page.waitForFunction(() => document.querySelector("#scrim").dataset.on === "true");
  await page.waitForTimeout(400);
};
const ids = (page, sel) => page.evaluate((s) => [...document.querySelectorAll(s)].map((li) => li.dataset.id), sel);

export async function themeChecks({ inState, check, settle, OUT, setPatch }) {
  /* ---- S2: theme ---- */
  // 7: nothing stored: the page follows the system, live.
  await inState("list", { scheme: "dark" }, async (page) => {
    const a = await theme(page);
    await page.emulateMedia({ colorScheme: "light" });
    await settle(page, 300);
    const b = await theme(page);
    check("TH7", "a fresh phone follows the system theme, live", a.attr === "dark" && a.page === PAGE.dark
      && b.attr === "light" && b.page === PAGE.light, JSON.stringify({ a, b }));
  });
  // 8, 10, 13, 15: pick Dark with the system on light, then System again.
  for (const width of [360, 430]) {
    await inState("list", { scheme: "light", width }, async (page) => {
      await openSheet(page);
      const first = await theme(page);
      await page.screenshot({ path: path.join(OUT, `light-${width}-this-phone.png`) });
      await page.click('#ap-seg [data-k="dark"]');
      await settle(page, 400);
      const dark = await theme(page);
      await page.screenshot({ path: path.join(OUT, `dark-${width}-this-phone.png`) });
      const box = await page.evaluate(() => {
        const r = (s) => document.querySelector(s).getBoundingClientRect();
        const b = [...document.querySelectorAll("#ap-seg button")].map((x) => x.getBoundingClientRect());
        return { h: b.map((x) => Math.round(x.height)), out: r("#sh-yes").top >= r("#ap-seg").bottom,
          cancel: r("#sh-no").top > r("#sh-yes").bottom, title: document.querySelector("#sh-t").textContent };
      });
      if (width === 360) {
        check("TH13", "the sheet opens with System checked; a tap on Dark switches the page and the sheet stays open",
          first.checked.join() === "system" && first.scrim === "true" && dark.attr === "dark" && dark.page === PAGE.dark
            && dark.scrim === "true" && dark.checked.join() === "dark", JSON.stringify({ first, dark }));
        await page.reload();
        await page.waitForSelector("#list-main:not([hidden]) .row-li");
        const kept = await theme(page);
        await page.emulateMedia({ colorScheme: "dark" });
        await page.emulateMedia({ colorScheme: "light" });
        await settle(page, 300);
        const still = await theme(page);
        check("TH8", "Dark is kept after a reload, and a system change does nothing", kept.attr === "dark"
          && still.attr === "dark", JSON.stringify({ kept, still }));
        await openSheet(page);
        await page.click('#ap-seg [data-k="system"]');
        await settle(page, 300);
        const sys = await theme(page);
        check("TH10", "System again follows the system", sys.attr === "light" && sys.checked.join() === "system",
          JSON.stringify(sys));
        // Arrow keys move the choice within the radio group.
        await page.focus('#ap-seg [data-k="system"]');
        await page.keyboard.press("ArrowRight");
        const k1 = await theme(page);
        await page.keyboard.press("ArrowLeft");
        await page.keyboard.press("ArrowLeft");
        const k2 = await theme(page);
        check("TH13", "arrow keys move between System, Light and Dark", k1.checked.join() === "light"
          && k2.checked.join() === "dark" && k2.attr === "dark", JSON.stringify({ k1, k2 }));
        await page.click('#ap-seg [data-k="system"]');
      }
      check("TH15", `This phone sheet at ${width} px: title, 44 px segments, Sign out under them, Cancel last`,
        box.title === "This phone" && box.h.every((x) => x === 44) && box.out && box.cancel, JSON.stringify(box));
    });
  }
  // 9: Light with the system on dark; the terminal colours follow (12).
  await inState("task", { scheme: "dark" }, async (page) => {
    const before = await page.evaluate(() => getComputedStyle(document.querySelector("#term")).backgroundColor);
    await page.evaluate(() => NxTheme.set("light"));
    await settle(page, 300);
    const after = await page.evaluate(() => ({ bg: getComputedStyle(document.querySelector("#term")).backgroundColor,
      attr: document.documentElement.dataset.theme }));
    await page.screenshot({ path: path.join(OUT, "light-on-dark-system-task.png") });
    check("TH9", "Light with the system on dark: the terminal uses the light tokens", after.attr === "light"
      && after.bg !== before, JSON.stringify({ before, after }));
    await page.evaluate(() => NxTheme.set("system"));
  });
  // 14: storage throws (private mode): the page works and follows the system.
  await inState("list", { scheme: "dark" }, async (page) => {
    await page.addInitScript(() => {
      const no = () => { throw new Error("blocked"); };
      try { Object.defineProperty(window, "localStorage", { get: no }); } catch {
        Storage.prototype.getItem = no; Storage.prototype.setItem = no;
      }
    });
    await page.reload();
    await page.waitForSelector("#list-main:not([hidden]) .row-li");
    await openSheet(page);
    await page.click('#ap-seg [data-k="light"]');
    await settle(page, 300);
    const t = await theme(page);
    check("TH14", "localStorage throws: the page works, starts at System and still switches", t.attr === "light"
      && t.checked.join() === "light", JSON.stringify(t));
  });

  /* ---- S1: scrollbars ---- */
  for (const scheme of ["light", "dark"]) {
    await inState("task", { scheme, width: 360, height: 640 }, async (page) => {
      const g = () => page.evaluate(() => {
        const term = document.querySelector("#term"), v = document.querySelector("#vbar"), p = document.querySelector("#panbar");
        const r = (e) => e.getBoundingClientRect(), th = r(document.querySelector("#th"));
        const cs = (e) => getComputedStyle(e);
        return {
          native: cs(term).scrollbarWidth, scroll: term.scrollHeight > term.clientHeight + 1, hidden: v.hidden,
          sh: term.scrollHeight, ch: term.clientHeight, st: term.scrollTop, track: r(v), thumb: r(v.firstElementChild),
          right: innerWidth - r(v).right, headGap: r(v).top - th.bottom,
          composerGap: r(document.querySelector("#composer")).top - r(v).bottom,
          pan: !p.hidden, panRect: r(p),
          colours: [cs(v).backgroundColor, cs(v.firstElementChild).backgroundColor, cs(p).backgroundColor,
            cs(p.firstElementChild).backgroundColor],
        };
      });
      const a = await g();
      check("SB5", `${scheme}: #vbar track and thumb colours equal #panbar`, a.colours[0] === a.colours[2]
        && a.colours[1] === a.colours[3], JSON.stringify(a.colours));
      if (!a.scroll) {
        check("SB3", `${scheme}: few lines: no vertical bar`, a.hidden && a.native === "none", JSON.stringify(a));
        return;
      }
      await page.evaluate(() => { const t = document.querySelector("#term"); t.style.scrollBehavior = "auto"; t.scrollTop = 0; });
      await settle(page, 200);
      const top = await g();
      await page.evaluate(() => { const t = document.querySelector("#term"); t.scrollTop = t.scrollHeight; });
      await settle(page, 200);
      const end = await g();
      await page.screenshot({ path: path.join(OUT, `${scheme}-term-vbar.png`) });
      const want = Math.max(24, (top.track.height * top.ch) / top.sh);
      check("SB1", `${scheme}: terminal: no native bar; #vbar 3 px, 5 px from the right, 6 px under the header and above the composer`,
        top.native === "none" && !top.hidden && Math.round(top.track.width) === 3 && Math.abs(top.right - 5) <= 1
          && Math.abs(top.headGap - 6) <= 2 && Math.abs(top.composerGap - (top.pan ? 14 : 6)) <= 2, JSON.stringify(top));
      check("SB2", `${scheme}: thumb size follows the part in view; at the top and the end it touches the track ends`,
        Math.abs(top.thumb.height - want) <= 2 && Math.abs(top.thumb.top - top.track.top) <= 1
          && Math.abs(end.thumb.bottom - end.track.bottom) <= 1, JSON.stringify({ top, end, want }));
      if (top.pan) {
        check("SB4", `${scheme}: the sideways and the vertical bar do not overlap`, top.track.bottom <= top.panRect.top,
          JSON.stringify({ v: top.track, p: top.panRect }));
      }
    });
  }
  // 6: the other scroll areas keep a thin native bar.
  await inState("task", {}, async (page) => {
    const w = await page.evaluate(() => ["#list-scroll", "#pane-files", "#nt-body", "#ts-list"]
      .map((s) => getComputedStyle(document.querySelector(s)).scrollbarWidth));
    check("SB6", "task list, Files pane, New task sheet and terminal list have a thin scrollbar", w.every((x) => x === "thin"),
      JSON.stringify(w));
  });

  /* ---- S3: list order ---- */
  await inState("list", {}, async (page) => {
    const needs = await ids(page, "#list-main li[data-id]");
    // tasks.json createdAt: T-0454 > T-0450 > T-0431 > T-0412 > T-0409 > T-0395 > T-0388.
    const want = ["T-0431", "T-0412", "T-0388"];
    const head = needs.filter((id) => want.includes(id));
    setPatch((all) => {
      for (const t of all.tasks) if (t.id === "T-0388") t.updatedAt = t.since = new Date().toISOString();
      return all;
    });
    await page.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
    await settle(page, 1200);
    const after = (await ids(page, "#list-main li[data-id]")).filter((id) => want.includes(id));
    setPatch(null);
    const mine = (await ids(page, "#list-main li[data-id]")).filter((id) => ["T-0450", "T-0454"].includes(id));
    check("SO17", "rows show newest created first in each block; an update does not move a row",
      head.join() === want.join() && after.join() === want.join() && mine.join() === "T-0454,T-0450",
      JSON.stringify({ needs, after, mine }));
  });
  // 18: Next waiting still opens the oldest wait first (T-0388, waiting 1 h in tasks.json).
  await inState("list", {}, async (page) => {
    await page.click("#t-next");
    await page.waitForFunction(() => document.querySelector("[data-view=task]").dataset.pos === "front");
    const title = await page.evaluate(() => document.querySelector("#t-title").textContent);
    check("SO18", "Next waiting opens the oldest wait first", /nightly export/.test(title), title);
  });
}
