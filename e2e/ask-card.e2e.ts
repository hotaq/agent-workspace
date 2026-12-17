// The compact Claude approval card (direction A) on the real built page: a long change folds to 6 lines, the toggle and the
// buttons answer a real click (mousedown, blur, click), Decline has the focus on arrival, and the card fits at 1200 and 420 px.
// `E2E_SHOTS=<folder>` also saves the screens (normal, hover, focus) for review; not part of the check.
import { expect, test } from "@playwright/test";
import { argsOf, emit, fakeTauri, settle } from "./fake-tauri.ts";

const DIR = "/Users/x/Projects/demo-app";
const at = Math.floor(Date.now() / 1000);
const part = (text: string) => ({ text, lines: text.split("\n").length, bytes: text.length, cutLines: 0, cutBytes: 0 });
const OLD = Array.from({ length: 24 }, (_, i) => `const row${i + 1} = ${i + 1};`);
const NEW = OLD.map((l, i) => (i === 3 ? "const row4 = 400;" : l));
const CARDS = {
  small: { paths: [{ path: `${DIR}/src/week.ts`, access: "write" }], shown: { old: part("const a = 1;\nconst b = 2;\nconst c = 3;"), new: part("const a = 1;\nconst b = 20;\nconst c = 3;"), all: false } },
  file: { paths: [{ path: `${DIR}/notes/week-12.md`, access: "write" }], shown: { new: part("# Week 12\n\n- Monday: tidy\n- Tuesday: rename"), all: false } },
  folded: { paths: [{ path: `${DIR}/data/rows.ts`, access: "write" }], shown: { new: part(Array.from({ length: 20 }, (_, i) => `const row${i + 1} = ${i + 1};`).join("\n")), all: false } },
  context: { paths: [{ path: `${DIR}/data/long.ts`, access: "write" }], shown: { old: part(OLD.join("\n")), new: part(NEW.join("\n")), all: false } },
} as const;

for (const width of [1200, 420]) for (const name of Object.keys(CARDS) as (keyof typeof CARDS)[]) {
  test(`${width} px: compact Claude card (${name})`, async ({ page }) => {
    await fakeTauri(page);
    await page.setViewportSize({ width, height: 760 });
    await page.goto("/");
    await settle(page, "chat_list", true, { chats: [{ chat: "c", title: "Tidy the README", createdAt: at, updatedAt: at, engine: "claude" }], next: null });
    await settle(page, "chat_folders", true, { chats: [], partial: false });
    await settle(page, "chat_new", true, { chat: "new-1" });
    if (width === 420) await page.locator("button.list-toggle:visible").click();
    await page.locator('li[data-managed-chat="c"] button.row').click();
    await settle(page, "chat_open", true, { chat: "c", engine: "claude", model: "claude-haiku-5-5", folder: DIR, loaded: false, turns: [], lastTurn: 0 });
    const pane = page.locator("section.pane:not([hidden])");
    await expect(pane.locator(".folder.fixed .name")).toHaveText("demo-app");
    await pane.locator("textarea").fill("Do it");
    await pane.locator("textarea").press("Enter");
    await emit(page, "chat://approval", { chat: "c", turn: 1, nonce: "n1", expiresInMs: 300_000, kind: "files", reason: null, ...CARDS[name] });
    const card = pane.locator(".ask-card");
    const decline = card.getByRole("button", { name: /^Decline/ });
    const once = card.getByRole("button", { name: "Allow once" });
    const shot = (n: string) => (process.env.E2E_SHOTS ? page.screenshot({ path: `${process.env.E2E_SHOTS}/${width}-${name}-${n}.png`, animations: "disabled" }) : Promise.resolve(null));
    await expect(card).toBeVisible();
    await expect(decline).toBeFocused(); // Decline has the focus on arrival
    await expect(decline).toHaveAttribute("aria-keyshortcuts", "Escape");
    await expect(decline.locator("kbd")).toHaveAttribute("aria-hidden", "true");
    await shot("normal");
    await once.hover();
    await shot("hover");
    const rows = card.locator(".ask-raw pre > span");
    const toggle = card.locator("button.lines");
    // 6 of 20 new lines; one changed line in 24 is 2 gaps + 1 context line each side + the − and + rows (nothing to fold)
    if (name === "folded" || name === "context") await expect(rows).toHaveCount(6);
    if (name === "folded") {
      await expect(toggle).toHaveText("Show 14 more lines");
      // a real click: mousedown, blur of the focused button, then click (the card must not lose the click)
      const b = (await toggle.boundingBox())!;
      await page.mouse.move(b.x + b.width / 2, b.y + b.height / 2);
      await page.mouse.down();
      await expect(decline).not.toBeFocused();
      await page.mouse.up();
      await expect(toggle).toHaveAttribute("aria-expanded", "true");
      await expect(toggle).toHaveText("Show fewer lines");
      await expect(rows).toHaveCount(20);
      const r = (await card.locator("pre").boundingBox())!;
      expect(r.height).toBeLessThanOrEqual(12 * 1.6 * 14 + 1); // the long text scrolls inside its box
      await shot("open");
      await toggle.click();
      await expect(rows).toHaveCount(6);
      await expect(toggle).toHaveAttribute("aria-expanded", "false");
      await toggle.focus();
      await shot("focus");
    } else {
      await expect(toggle).toHaveCount(0);
      await decline.focus();
      await shot("focus");
    }
    const r = (await card.boundingBox())!;
    expect(r.x + r.width).toBeLessThanOrEqual(width + 0.5);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
    // Allow once answers a real click on the button
    const o = (await once.boundingBox())!;
    await page.mouse.move(o.x + o.width / 2, o.y + o.height / 2);
    await page.mouse.down();
    await page.mouse.up();
    expect(await argsOf(page, "chat_approve")).toEqual({ chat: "c", turn: 1, nonce: "n1", decision: "once" });
  });
}
