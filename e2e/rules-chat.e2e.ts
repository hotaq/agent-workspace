// S36 PR 4 in the real built page (WebKit) with a fake Tauri: the rule card and its lines at 420 and 1200 px, by keyboard
// only. Sample data only.
import { expect, test, type Page } from "@playwright/test";
import { argsOf, emit, fakeTauri, settle } from "./fake-tauri.ts";

const pane = "section.pane:not([hidden])";
const THAI = "ต่อไปตอบเป็นภาษาไทยเสมอ";
const EN = "ต่อไปตอบเป็นภาษาอังกฤษเสมอ";
const LONG = "ต่อไปตอบเป็นภาษาไทยเสมอ ใช้คำง่ายๆ ที่คนไม่เขียนโค้ดก็เข้าใจ บอกชื่อไฟล์และเลขบรรทัดของทุกปัญหา เรียงจากเรื่องสำคัญก่อน อย่าแก้โค้ดให้เองจนกว่าจะสั่ง และถ้าไม่แน่ใจตรงไหนให้ถามก่อนลงมือทำทุกครั้ง แล้วสรุปท้ายคำตอบสั้นๆ ว่าควรแก้อะไรก่อน";
const SHOTS = process.env.SHOTS_DIR; // set to keep the screenshots for review

type Card = { suggestionId: string; text: string; replaces?: { id: string; text: string }; outside?: boolean };

const DEFAULT = { id: "default", name: "Default", role: "General", color: 8, chats: 0, unread: 0 };
const OWN = { id: "rev", name: "Review", role: "General", color: 1, chats: 0, unread: 0 };

/** One answered turn of a chat of Default (`own`: of the bot Review), with its activity rows (`refused` codes) and rule cards */
async function asked(page: Page, width: number, cards: Card[], refused: string[] = [], own = false) {
  await fakeTauri(page);
  await page.setViewportSize({ width, height: 760 });
  await page.goto("/");
  await settle(page, "chat_list", true, { chats: [], next: null });
  await settle(page, "bot_list", true, { bots: own ? [OWN, DEFAULT] : [DEFAULT], pins: [], hidden: 0, broken: [], partial: false });
  if (own) {
    // a new chat starts as Default's: let it, then open Review's from its row (a drawer at 420)
    await settle(page, "chat_new", true, { chat: "c0", folder: null });
    if (width <= 560) await page.locator("button.list-toggle:visible").click();
    await page.locator('nav [data-bot="rev"]').click();
  }
  await settle(page, "chat_new", true, { chat: "c1", folder: null });
  const box = page.locator(`${pane} textarea`).last();
  await expect(box).toBeEnabled();
  await box.fill(THAI);
  await box.press("Enter");
  await expect(page.locator(`${pane} header .status`)).toHaveText(/· Working$/);
  for (const [i, error] of refused.entries()) await emit(page, "chat://activity", { chat: "c1", turn: 1, item: `m${i}`, kind: "memory", phase: "completed", status: "declined", detail: { tool: "rule_add", error } });
  for (const c of cards) await emit(page, "chat://suggestion", { chat: "c1", turn: 1, rule: true, outside: false, ...c });
  await settle(page, "chat_send", true, { turn: 1, text: "ได้เลย", parts: ["ได้เลย"] });
  await expect(page.locator(`${pane} header .status`)).toHaveText(/Ready/);
  return { box, card: page.locator(`${pane} [data-testid=rule-card]`), lines: page.locator(`${pane} [data-testid=rule-line]`) };
}

/** Nothing sticks out of the window; keeps the picture when asked */
async function fits(page: Page, width: number, name: string) {
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
  // the chat itself scrolls, so text that runs off shows there and not on the page
  expect(await page.locator(`${pane} main`).evaluate((e) => e.scrollWidth - e.clientWidth), name).toBeLessThanOrEqual(0);
  for (const b of await page.locator(`${pane} .rule-line, ${pane} .rule-line button, ${pane} .rule-line .tgt`).all()) {
    const r = (await b.boundingBox())!;
    expect(r.x + r.width, `${name} at ${width}`).toBeLessThanOrEqual(width);
  }
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/${name}-${width}.png` });
}

/** WebKit on macOS leaves buttons out of Tab unless Alt is held */
const tab = (page: Page, back = false) => page.keyboard.press(back ? "Alt+Shift+Tab" : "Alt+Tab");

for (const width of [420, 1200]) {
  test(`${width} px: ask, edit, too long, refused, added and undone, by keyboard`, async ({ page }) => {
    const { box, card, lines } = await asked(page, width, [{ suggestionId: "s1", text: THAI }]);
    const no = card.getByRole("button", { name: "Don’t add" });
    const edit = card.getByRole("button", { name: "Edit" });
    const add = card.getByRole("button", { name: "Add rule" });
    await expect(no).toBeFocused();
    await expect(card.locator(".tgt")).toHaveText(`“${THAI}”`);
    await fits(page, width, "01-ask");

    await tab(page);
    await expect(edit).toBeFocused();
    await page.keyboard.press("Enter");
    const field = card.getByRole("textbox", { name: "Rule" });
    await expect(field).toBeFocused();
    await fits(page, width, "02-edit");
    await field.fill(LONG);
    await expect(add).toBeDisabled();
    await expect(card.locator(".bad")).toHaveText(/^\d+ characters too long\. Make it shorter to add it\.$/);
    await expect(card.locator(".bad")).not.toHaveCSS("color", await card.locator(".warn:not(.bad)").evaluate((e) => getComputedStyle(e).color));
    await fits(page, width, "03-too-long");
    await page.keyboard.press("Escape");
    await expect(edit).toBeFocused();
    await expect(card.locator(".tgt")).toHaveText(`“${THAI}”`);

    await page.keyboard.press("Enter");
    await field.fill("ใช้รหัส demo-sample-key ทุกครั้งที่ทดสอบ");
    await tab(page);
    await tab(page);
    await expect(add).toBeFocused();
    await page.keyboard.press("Enter");
    expect(await argsOf(page, "rule_card_accept")).toEqual({ chat: "c1", suggestionId: "s1", text: "ใช้รหัส demo-sample-key ทุกครั้งที่ทดสอบ" });
    await settle(page, "rule_card_accept", false, { kind: "rule_secret", message: "x" });
    await expect(field).toBeFocused();
    await expect(field).toHaveValue("ใช้รหัส demo-sample-key ทุกครั้งที่ทดสอบ");
    await expect(card.getByRole("alert")).toHaveText("Rule not added. It looks like a password or key.");
    await fits(page, width, "04-refused");
    const red = await card.locator(".bad").evaluate((e) => getComputedStyle(e).color);

    await field.fill(THAI);
    await tab(page);
    await tab(page);
    await page.keyboard.press("Enter");
    await settle(page, "rule_card_accept", true, { id: "r1", text: THAI });
    await expect(card).toHaveCount(0);
    await expect(box).toBeFocused();
    await expect(lines).toHaveText([`Rule added“${THAI}”Undo`]);
    await expect(page.locator(`${pane} header .status`)).toContainText(`Rule added “${THAI}”`);
    await fits(page, width, "05-added");

    await lines.getByRole("button", { name: "Undo" }).focus();
    await page.keyboard.press("Enter");
    await settle(page, "rule_undo", false, { kind: "rule_not_saved", message: "x" });
    await expect(lines.locator(".bad")).toHaveText("Not undone. Try again.");
    await expect(lines.locator(".bad")).toHaveCSS("color", red);
    await page.keyboard.press("Enter");
    expect(await argsOf(page, "rule_undo")).toEqual({ chat: "c1", id: "r1", text: THAI });
    await settle(page, "rule_undo", true);
    await expect(lines).toHaveText([`Rule removed“${THAI}”New chats won’t follow it.`]);
    await expect(lines).toBeFocused();
    await fits(page, width, "06-removed");
  });

  test(`${width} px: a replace shows two rules of 200 characters in full`, async ({ page }) => {
    const rest = [...LONG].slice(0, 199).join("");
    const { card } = await asked(page, width, [{ suggestionId: "s1", text: `ข${rest}`, replaces: { id: "r0", text: `ก${rest}` } }]);
    await expect(card).toContainText(`ก${rest}`);
    await expect(card).toContainText(`ข${rest}`);
    await expect(card).toContainText("Your choice applies to every new chat.");
    // nothing is cut off: no ellipsis, and the text takes the height it needs
    for (const el of await card.locator(".tgt.two, .tgt.two > span").all()) expect(await el.evaluate((e) => e.scrollWidth <= e.clientWidth + 1 && e.scrollHeight <= e.clientHeight + 1 && getComputedStyle(e).whiteSpace)).toBe("normal");
    await fits(page, width, "16-replace-long");
  });

  test(`${width} px: a long word with no break wraps, on the replace card and in Edit`, async ({ page }) => {
    const name = "Use sample_project_release_checklist_for_the_whole_team_2026_final_v2 every time";
    const { card } = await asked(page, width, [{ suggestionId: "s1", text: "W".repeat(200), replaces: { id: "r0", text: THAI } }, { suggestionId: "s2", text: name }]);
    await fits(page, width, "17-long-word-replace");
    await page.keyboard.press("Escape");
    await settle(page, "memory_suggestion_dismiss", true);
    await card.getByRole("button", { name: "Edit" }).click();
    expect(await card.getByRole("textbox").evaluate((e) => e.scrollWidth - e.clientWidth)).toBeLessThanOrEqual(0);
    await fits(page, width, "18-long-word-edit");
  });

  test(`${width} px: replace, keep old and keep both, by keyboard`, async ({ page }) => {
    const old = { id: "r0", text: THAI };
    const { card, lines } = await asked(page, width, [{ suggestionId: "s1", text: EN, replaces: old }, { suggestionId: "s2", text: EN, replaces: old }, { suggestionId: "s3", text: "บอกเหตุผลสั้นๆ ทุกครั้งที่ตั้งชื่อ", replaces: old }]);
    await expect(card.getByRole("button", { name: "Keep old" })).toBeFocused();
    await fits(page, width, "07-replace");
    await tab(page);
    await tab(page);
    await page.keyboard.press("Enter");
    expect(await argsOf(page, "rule_card_replace")).toEqual({ chat: "c1", suggestionId: "s1" });
    await settle(page, "rule_card_replace", true, { id: "r1", text: EN });
    await expect(lines).toHaveText([`Rule replaced“${EN}”Undo`]);
    // the next card comes: Esc in it keeps the old rule
    await expect(card.getByRole("button", { name: "Keep old" })).toBeFocused();
    await fits(page, width, "08-replaced");
    await page.keyboard.press("Escape");
    await settle(page, "memory_suggestion_dismiss", true);
    await expect(card.getByRole("button", { name: "Keep old" })).toBeFocused();
    await tab(page);
    await page.keyboard.press("Enter");
    await settle(page, "rule_card_accept", true, { id: "r2", text: "บอกเหตุผลสั้นๆ ทุกครั้งที่ตั้งชื่อ" });
    await lines.first().getByRole("button", { name: "Undo" }).focus();
    await page.keyboard.press("Enter");
    expect(await argsOf(page, "rule_undo")).toEqual({ chat: "c1", id: "r1", text: EN, old: THAI });
    await settle(page, "rule_undo", true);
    await expect(lines).toHaveText([`Old rule is back“${THAI}”`, `Old rule kept“${THAI}”`, "Rule added“บอกเหตุผลสั้นๆ ทุกครั้งที่ตั้งชื่อ”Undo"]);
    await fits(page, width, "09-back-kept-both");
    await lines.last().getByRole("button", { name: "Undo" }).click();
    await settle(page, "rule_undo", false, { kind: "rule_changed", message: "x" });
    await expect(lines.last()).toHaveText("Not undone. This rule was changed or deleted.Open rules");
    await fits(page, width, "10-not-undone");
  });

  test(`${width} px: the lines that say why nothing was saved; Open rules opens the bot's settings`, async ({ page }) => {
    const { card, lines } = await asked(page, width, [{ suggestionId: "s1", text: EN, replaces: { id: "r0", text: THAI } }], ["rule_full", "rule_long", "rule_unreadable", "rule_secret", "rule_hidden", "rule_same"]);
    await card.getByRole("button", { name: "Replace" }).click();
    await settle(page, "rule_card_replace", false, { kind: "rule_changed", message: "x" });
    await settle(page, "memory_suggestion_dismiss", true);
    await expect(lines).toHaveCount(7);
    await expect(lines.last()).toHaveText("Rule not replaced. The old rule was changed or deleted, so nothing was saved.Open rules");
    await fits(page, width, "11-why-not");
    await page.locator(`${pane} main`).evaluate((m) => (m.scrollTop = 0));
    await fits(page, width, "12-why-not-top");
    const open = lines.first().getByRole("button", { name: "Open rules" });
    await open.focus();
    await page.keyboard.press("Enter");
    await expect(page.locator(".bot-settings h2")).toHaveText("Default");
  });

  for (const own of [false, true]) test(`${width} px: Open rules lands on Rules with the focus on Add rule, ${own ? "a bot of its own" : "Default"}`, async ({ page }) => {
    const { lines } = await asked(page, width, [], ["rule_long"], own);
    // the button stands right under the words
    const words = (await lines.locator(".verb").boundingBox())!;
    const open = lines.getByRole("button", { name: "Open rules" });
    const button = (await open.boundingBox())!;
    expect(button.y).toBeGreaterThanOrEqual(words.y + words.height);
    expect(Math.abs(button.x - words.x)).toBeLessThanOrEqual(1);
    await open.click();
    await settle(page, "rule_list", true, [{ id: "a", text: THAI }]);
    const add = page.getByRole("button", { name: "Add rule" });
    await expect(add).toBeFocused();
    await expect(add).toBeInViewport();
    await expect(page.locator(".bot-settings h2")).toHaveText(own ? "Review" : "Default");
    await page.waitForTimeout(150); // the focus ring comes a moment later
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/open-rules-${own ? "own" : "default"}-${width}.png` });
  });

  test(`${width} px: a chat that read other text warns on the card, asking, editing and replacing`, async ({ page }) => {
    const { card } = await asked(page, width, [{ suggestionId: "s1", text: THAI, outside: true }, { suggestionId: "s2", text: EN, outside: true, replaces: { id: "r0", text: THAI } }, { suggestionId: "s3", text: THAI }]);
    const warning = card.locator(".from");
    /** the buttons come after the warning, on a row under it */
    const under = async () => expect((await card.getByRole("button").first().boundingBox())!.y).toBeGreaterThanOrEqual(await warning.boundingBox().then((b) => b!.y + b!.height));
    await expect(card.getByRole("button", { name: "Don’t add" })).toBeFocused();
    await expect(warning).toHaveText(/^This rule may come from something this chat read/);
    await under();
    await fits(page, width, "19-outside-ask");
    await card.getByRole("button", { name: "Edit" }).click();
    await expect(warning).toBeVisible();
    await under();
    await fits(page, width, "20-outside-edit");
    await card.getByRole("button", { name: "Cancel" }).click();
    await card.getByRole("button", { name: "Don’t add" }).click();
    await settle(page, "memory_suggestion_dismiss", true);
    await expect(card.getByRole("button", { name: "Keep old" })).toBeFocused();
    await expect(warning).toHaveText(/^The new rule may come from something this chat read/);
    await under();
    await fits(page, width, "21-outside-replace");
    await page.keyboard.press("Escape");
    await settle(page, "memory_suggestion_dismiss", true);
    await expect(card.locator(".tgt")).toHaveText(`“${THAI}”`);
    await expect(warning).toHaveCount(0);
    await fits(page, width, "22-no-warning");
  });
}
