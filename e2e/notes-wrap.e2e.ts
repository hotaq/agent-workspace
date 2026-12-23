// Notes: a very long word in a note's text breaks inside the page, code and tables still scroll sideways, and a banner's one line
// stands in the middle of its button. The Notes commands are answered inside the page; the look is the app's own.
import { expect, test, type Locator } from "@playwright/test";
import { fakeTauri, settle } from "./fake-tauri.ts";

const SHOTS = process.env.NOTES_SHOTS; // a folder: the screenshots of each state are written there
const LONG = "sample-long-word-".replaceAll("-", "").repeat(16);

// 700 px has the sidebar open, so the note is at its narrowest
for (const width of [1200, 700, 420]) {
  test(`${width} px: long words in a note wrap, code and tables scroll, a banner keeps room for its text`, async ({ page }) => {
    await fakeTauri(page);
    await page.addInitScript((long) => {
      const w = window as unknown as { __TAURI_INTERNALS__: { invoke: (cmd: string, args: Record<string, unknown>) => Promise<unknown> }; __refuse: string };
      const bot = { agent: "default", label: "Default" };
      const note = { id: "r", folder: `demo-${long.slice(0, 55)}`, title: "Release checklist", tags: [], size: 1, rev: "1", shared: false, flagged: false, seenBy: [] };
      const body = [
        `The sample word is ${long} and the text goes on.`,
        `- In a list: ${long}\n- A link to a note: [[${long.slice(0, 112)}]]`,
        `## Heading ${long}`,
        `![](https://example.com/${long}.png)`,
        `[A web page](https://example.com/${long})`,
        `\`\`\`sh\necho ${long}\n\`\`\``,
        `| Name | Value |\n| --- | --- |\n| Sample | ${long} |`,
        "See [[Not written yet]].",
      ].join("\n\n");
      w.__refuse = "note_io";
      const orig = w.__TAURI_INTERNALS__.invoke;
      w.__TAURI_INTERNALS__.invoke = (cmd, args) => {
        switch (cmd) {
          case "note_list": return Promise.resolve({ notes: [note, { ...note, id: "l", title: long.slice(0, 112) }], bots: [bot], bytes: 1, limit: 1000, truncated: false, accessUnsafe: false });
          case "access_get": return Promise.resolve({ bots: [bot], rules: [], accessUnsafe: false });
          case "access_preview": return Promise.resolve({ always: [], relevant: [] });
          case "note_backlinks": return Promise.resolve({ linked: [{ note: { ...note, id: "l", title: long.slice(0, 112) }, snippet: long }], mentions: [] });
          case "note_get": return Promise.resolve({ ...note, body });
          case "note_create": { const [kind, why] = w.__refuse.split("-"); return Promise.reject({ kind, message: "x", why }); }
          default: return orig(cmd, args);
        }
      };
    }, LONG);
    await page.setViewportSize({ width, height: 900 });
    await page.goto("/");
    await settle(page, "chat_list", true, { chats: [], next: null });
    await settle(page, "chat_new", true, { chat: "new" });
    if (width === 420) await page.getByRole("button", { name: /show sidebar/i }).click();
    await page.getByRole("button", { name: "Notes", exact: true }).click();
    const notes = page.locator("section.notes-pane");
    await notes.locator(".nrow").filter({ hasText: "Release checklist" }).first().click();
    const body = notes.locator(".note-body");
    await expect(body).toBeVisible();
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/${width}-long-word.png` });

    await expect(body.locator("button.wl")).toBeVisible(); // the long title is a link, not plain text
    const over = (loc: Locator) => loc.evaluate((e) => e.scrollWidth - e.clientWidth);
    await expect(notes.locator(".bl")).toBeVisible();
    for (const loc of [body, notes.locator(".crumb"), notes.locator(".bl"), notes.locator(".nv")]) expect(await over(loc)).toBeLessThanOrEqual(0); // nothing runs past the right edge
    expect(await over(body.locator(".code pre"))).toBeGreaterThan(0); // code and tables keep their own sideways scroll
    expect(await over(body.locator(".table-wrap"))).toBeGreaterThan(0);

    // the address a web link asks about is a long word too
    await body.getByText("A web page").click();
    const ask = notes.locator(".note-banner").filter({ hasText: "in your browser?" });
    await expect(ask).toBeVisible();
    await notes.locator(".nv h2").scrollIntoViewIfNeeded();
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/${width}-link.png` });
    expect(await over(ask)).toBeLessThanOrEqual(0);
    for (const b of [ask, notes.locator(".nv .note-banner").filter({ hasText: "No bot sees" })]) {
      const [box, text, btn] = [(await b.boundingBox())!, (await b.locator("p").boundingBox())!, (await b.locator(".act").first().boundingBox())!];
      expect(btn.x + btn.width).toBeLessThanOrEqual(box.x + box.width - (text.x - box.x) + 1); // the same room on the right as on the left
      expect(text.width).toBeGreaterThan(100); // the button never squeezes the text to a few letters a line
      if (width === 1200) expect(Math.abs(text.y - btn.y)).toBeLessThanOrEqual(1); // more lines: the button stays at the top
      else expect(btn.y).toBeGreaterThanOrEqual(text.y + text.height);
    }
    await ask.getByRole("button", { name: "Cancel" }).click();

    // a refused action: one line is level with the button; more lines (or a narrow window) start at the top left
    const bar = page.locator(".notes-pane > .note-banner.bad");
    for (const kind of ["note_io", "note_secret_detected", "note_secret_detected-folder"]) { // the last has the longest words
      await page.evaluate((k) => { (window as unknown as { __refuse: string }).__refuse = k; }, kind);
      await body.getByRole("button", { name: "Create" }).click();
      await expect(bar).toContainText({ note_io: "can’t be written", note_secret_detected: "the note wasn’t saved" }[kind] ?? "it uses this note’s Category");
      await notes.locator(".nv h2").scrollIntoViewIfNeeded();
      if (SHOTS) await page.screenshot({ path: `${SHOTS}/${width}-bar-${kind}.png` });
      const [text, btn] = [(await bar.locator("p").boundingBox())!, (await bar.locator(".act").boundingBox())!];
      if (width === 700) expect(text.width).toBeGreaterThan(100);
      else if (width === 1200) expect(Math.abs(text.y + text.height / 2 - (btn.y + btn.height / 2))).toBeLessThanOrEqual(1);
      else {
        expect(btn.y).toBeGreaterThanOrEqual(text.y + text.height);
        expect(Math.abs(text.x - btn.x)).toBeLessThanOrEqual(1);
      }
      await bar.locator(".act").click();
    }
  });
}
