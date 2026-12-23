// S10 PR 3 in the real built page (WebKit) with a fake Tauri: a folder chat's chip, steps and Allow / Decline card,
// at 1200 and 420 px. The look is UX/UI's (app.css); this checks the wiring, focus and keys in a real engine, and
// the `@motion` part measures the card and step open/close against UX/UI's motion tokens.
import { expect, test, type Page } from "@playwright/test";
import { argsOf, emit, fakeTauri, settle } from "./fake-tauri.ts";
import { measureMotion } from "./motion.ts";

const DIR = "/Users/x/Projects/demo-app";
const pane = "section.pane:not([hidden])";

async function folderChat(page: Page, width = 1200) {
  await fakeTauri(page);
  await page.setViewportSize({ width, height: 760 });
  await page.goto("/");
  await settle(page, "chat_list", true, { chats: [], next: null });
  expect(await argsOf(page, "chat_new")).toEqual({ last: true });
  await settle(page, "chat_new", true, { chat: "c1", folder: DIR });
  await expect(page.locator(`${pane} textarea`)).toBeEnabled();
}

async function sendAndRun(page: Page) {
  const box = page.locator(`${pane} textarea`);
  await box.fill("Fix the week number and run the tests");
  await box.press("Enter"); // chat_send is never settled here: the turn keeps running
  await expect(page.locator(`${pane} header .status`)).toHaveText("Codex · Working");
}

const activity = (item: string, kind: string, phase: string, status: string | null, detail: object) => ({ chat: "c1", turn: 1, item, kind, phase, status, detail });

for (const width of [1200, 420]) {
  test(`a folder chat at ${width}: chip, steps, the card, Esc declines, Allow once`, async ({ page }) => {
    await folderChat(page, width);
    const chip = page.locator(`${pane} button.folder`);
    await expect(chip).toHaveText("demo-app");
    await expect(page.locator(`${pane} main .blank p`).first()).toContainText("in demo-app, and can read other files on this Mac, without asking");
    await chip.click();
    const menu = page.getByRole("menu", { name: "Work folder" });
    await expect(menu).toBeVisible();
    await expect(menu.getByRole("menuitemradio").first()).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(menu).toHaveCount(0);
    await expect(chip).toBeFocused();

    const box = page.locator(`${pane} textarea`);
    await box.fill("Fix the week number and run the tests");
    await box.press("Enter");
    await expect(page.locator(`${pane} .folder.fixed`)).toHaveText("demo-app");
    await emit(page, "chat://activity", activity("f1", "fileChange", "completed", "completed", { changes: [{ path: `${DIR}/src/week.ts`, kind: "update", diff: "@@ -1 +1 @@\n-a\n+b\n" }] }));
    await emit(page, "chat://activity", activity("c1", "command", "started", "inProgress", { command: "/bin/zsh -c 'npm test'", cwd: DIR }));
    await emit(page, "chat://activity", activity("c1", "command", "output", null, { delta: "PASS src/date.test.ts\nRUNS src/report.test.ts\n" }));
    await page.locator(`${pane} [data-testid=fold] > summary`).click(); // the steps sit in the fold line under the reply
    const steps = page.locator(`${pane} [data-testid=step]`);
    await expect(steps).toHaveCount(2);
    await expect(steps.nth(0)).toHaveAttribute("data-kind", "edit");
    await expect(steps.nth(0).locator(".tgt")).toHaveText("src/week.ts"); // inside the folder: named from there
    await expect(steps.nth(1)).toHaveAttribute("data-state", "running");
    await expect(steps.nth(1).locator("pre.live")).toHaveText("PASS src/date.test.ts\nRUNS src/report.test.ts");

    await emit(page, "chat://approval", { chat: "c1", turn: 1, nonce: "n1", expiresInMs: 300000, kind: "patch", reason: "The shared config sets the target.", paths: ["/Users/x/Projects/shared-config/tsconfig.base.json"], diff: "@@ -3 +3 @@\n-  \"target\": \"ES2020\",\n+  \"target\": \"ES2022\",\n" });
    const card = page.getByRole("alertdialog");
    await expect(card).toBeVisible();
    await expect(card.getByRole("button", { name: "Decline" })).toBeFocused();
    // owner (#76): no ring on the auto-focus; the first key press shows it
    await expect(card.getByRole("button", { name: "Decline" })).toHaveAttribute("data-ring", "off");
    await page.keyboard.press("Shift");
    await expect(card.getByRole("button", { name: "Decline" })).toHaveAttribute("data-ring", "on");
    await expect(page.locator(`${pane} header .status`)).toHaveText("Codex · Needs you");
    const cardBox = (await card.boundingBox())!;
    expect(cardBox.x).toBeGreaterThanOrEqual(0);
    expect(cardBox.x + cardBox.width).toBeLessThanOrEqual(width);
    await page.keyboard.press("Escape");
    expect(await argsOf(page, "chat_approve")).toEqual({ chat: "c1", turn: 1, nonce: "n1", decision: "decline" });
    await settle(page, "chat_approve", true, null);
    await expect(card).toHaveCount(0);
    await expect(page.locator(`${pane} [data-testid=step-log] .verb`)).toHaveText("You declined");
    await expect(box).toBeFocused();
    await expect(page.locator(`${pane} header .status`)).toHaveText("Codex · Working");

    await emit(page, "chat://approval", { chat: "c1", turn: 1, nonce: "n2", expiresInMs: 300000, kind: "mcp", server: "github", tool: "create_issue", arguments: "{\"repo\":\"sample-org/demo-app\"}" });
    await page.getByRole("button", { name: "Allow once" }).click();
    expect(await argsOf(page, "chat_approve")).toEqual({ chat: "c1", turn: 1, nonce: "n2", decision: "once" });
    await expect(page.locator(`${pane} [data-testid=step-log] .verb`).nth(1)).toHaveText("Sending your answer…"); // until Rust answers
    await settle(page, "chat_approve", true, { granted: "all" });
    await expect(page.locator(`${pane} [data-testid=step-log] .verb`).nth(1)).toHaveText("You allowed once");
  });
}

// S17 follow-ups: a Codex card says what it could not show (characters shown as ⟨U+XXXX⟩, a cut diff with its count), whole on screen.
// `E2E_SHOTS=<folder>` also saves the screens (for review; not part of the check).
for (const width of [1200, 420]) {
  test(`${width} px: Codex cards say what they could not show`, async ({ page }) => {
    await folderChat(page, width);
    await sendAndRun(page);
    const card = page.getByRole("alertdialog");
    const whole = async () => {
      const r = (await card.boundingBox())!;
      expect(r.x).toBeGreaterThanOrEqual(0);
      expect(r.x + r.width).toBeLessThanOrEqual(width + 0.5);
      const b = (await card.locator(".ask-btns").boundingBox())!;
      expect(b.y + b.height).toBeLessThanOrEqual(760 + 0.5);
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
    };
    const shot = (n: string) => (process.env.E2E_SHOTS ? page.screenshot({ path: `${process.env.E2E_SHOTS}/${width}-${n}.png`, animations: "disabled" }) : Promise.resolve(null));
    // an MCP call whose texts hide characters (a zero-width space in the server, a line separator and a tag character in the arguments)
    await emit(page, "chat://approval", { chat: "c1", turn: 1, nonce: "n1", expiresInMs: 300000, kind: "mcp", server: "git⟨U+200B⟩hub", tool: "create_issue", arguments: "{\"title\":\"fix⟨U+2028⟩it\",\"body\":\"ok⟨U+E0041⟩⟨U+E0100⟩\"}", hidden: 4 });
    await expect(card.locator(".ask-seen")).toHaveText("This text has 4 hidden characters, shown as ⟨U+…⟩.");
    await expect(card.locator(".ask-raw pre")).toContainText("fix⟨U+2028⟩it");
    await whole();
    await shot("mcp-hidden");
    await page.keyboard.press("Escape");
    await settle(page, "chat_approve", true, null);
    // a diff cut at 64 KiB: the lines and size left out are said, with the reason as a quote under it
    const diff = Array.from({ length: 30 }, (_, i) => `+const row${i} = ${i};`).join("\n") + "\n";
    await emit(page, "chat://approval", { chat: "c1", turn: 1, nonce: "n2", expiresInMs: 300000, kind: "patch", reason: "The shared config sets the target.", paths: ["/Users/x/Projects/shared-config/tsconfig.base.json"], diff, cutLines: 36, cutBytes: 5120 });
    await expect(card.locator(".ask-seen")).toHaveText("… 36 more lines (5 KB) not shown. Codex will write this part too. Decline if you need to see it first.");
    await expect(card.locator(".ask-raw + .ask-seen + .why")).toHaveCount(1);
    await whole();
    await shot("diff-cut");
  });
}

for (const width of [1200, 420]) {
  test(`the MCP servers chip at ${width}: a click opens its list, Esc closes it (WebKit focuses no clicked button), a click outside too`, async ({ page }) => {
    await folderChat(page, width);
    await settle(page, "chat_mcp_servers", true, [{ name: "demo", status: "connected" }, { name: "drive", status: "signIn" }]);
    const mcp = page.locator(`${pane} .mcp-btn`);
    await expect(mcp).toHaveText(/2 MCP servers.*1 not connected/);
    await mcp.click();
    const list = page.getByRole("dialog", { name: "MCP servers" });
    await expect(list).toBeVisible();
    await expect(mcp).toBeFocused();
    await expect(mcp).toHaveAttribute("aria-expanded", "true");
    await page.keyboard.press("Escape");
    await expect(list).toHaveCount(0);
    await expect(mcp).toBeFocused();
    await mcp.click();
    await list.locator(".mcp-name").first().click(); // a click inside keeps it open
    await expect(list).toBeVisible();
    await page.locator(`${pane} main`).click({ position: { x: 5, y: 5 } });
    await expect(list).toHaveCount(0);
    await mcp.click();
    await page.keyboard.press("Tab"); // Tab away closes it
    await expect(list).toHaveCount(0);
  });
}

test("a message typed while a card waits declines it and goes to Codex as the reason", async ({ page }) => {
  await folderChat(page);
  const box = page.locator(`${pane} textarea`);
  await box.fill("go");
  await box.press("Enter");
  await box.fill("Leave shared-config alone.");
  await emit(page, "chat://approval", { chat: "c1", turn: 1, nonce: "n1", expiresInMs: 300000, kind: "files", reason: null, paths: [{ path: "/Users/x/Projects/shared-config/a.json", access: "read" }] });
  await expect(box).toBeFocused(); // you were typing: focus stays
  await expect(page.getByRole("button", { name: "Decline and send" })).toBeVisible();
  await box.press("Enter");
  expect(await argsOf(page, "chat_approve")).toEqual({ chat: "c1", turn: 1, nonce: "n1", decision: "decline" });
  expect(await argsOf(page, "chat_steer")).toEqual({ chat: "c1", text: "Leave shared-config alone.", turn: 1 });
  await settle(page, "chat_approve", true, { granted: null });
  await expect(page.locator(`${pane} [data-testid=step-log] .verb`)).toHaveText("You declined with a reply");
});

for (const reducedMotion of ["no-preference", "reduce"] as const) {
  test.describe(reducedMotion, () => {
    test.use({ reducedMotion });
    // the S10 CSS (UX/UI): a step body fades in and its chevron turns (--t-fast), the card fades in (--t-move), its line too
    test("S10 card and step open/close motion", { tag: "@motion" }, async ({ page }) => {
      const reduced = reducedMotion === "reduce";
      await folderChat(page, 800);
      await sendAndRun(page);
      await test.step("A finished step opens and closes", async () => {
        await emit(page, "chat://activity", activity("c1", "command", "completed", "completed", { command: "npm test", exitCode: 0, output: "ok\n" }));
        await page.locator(`${pane} [data-testid=fold] > summary`).click();
        const summary = page.locator(`${pane} details.step summary`);
        // opening: the body is drawn and fades in, the chevron turns; closing is instant (details), only the chevron turns back
        const chev = { selector: "details.step summary .chev", token: "--t-fast", property: "transform" } as const;
        await measureMotion(page, [{ selector: "details.step .step-body > *", token: "--t-fast" }, chev], () => summary.click(), reduced);
        await measureMotion(page, [chev], () => summary.click(), reduced);
      });
      await test.step("The card comes, then turns into its line", async () => {
        // the page's first card: its outlines are borders, not inset shadows, so CI paints its first frame in time (#76)
        await measureMotion(page, [{ selector: ".ask-card", token: "--t-move" }],
          () => emit(page, "chat://approval", { chat: "c1", turn: 1, nonce: "n1", expiresInMs: 300000, kind: "mcp", server: "github", tool: "create_issue", arguments: "{}" }), reduced);
        await measureMotion(page, [{ selector: ".step.answered", token: "--t-fast" }], () => page.keyboard.press("Escape"), reduced);
      });
    });
  });
}
