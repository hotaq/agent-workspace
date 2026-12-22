import { expect, test, type Page } from "@playwright/test";
import { argsOf, fakeTauri, settle } from "./fake-tauri.ts";

const path = "/Users/x/Projects/demo-app";
const note = (id: string, text: string) => ({ id, text, updatedAt: 1 });
const long = "W".repeat(500);
const sample = note("sample", long);
const listing = (notes: ReturnType<typeof note>[]) => ({
  notes,
  bytes: notes.reduce((bytes, n) => bytes + new TextEncoder().encode(n.text).length, 0),
  limit: 8192,
});

async function chat(page: Page, width: number, folder?: string) {
  await fakeTauri(page);
  await page.setViewportSize({ width, height: 480 });
  await page.goto("/");
  await settle(page, "chat_list", true, { chats: [], next: null });
  await settle(page, "chat_new", true, { chat: "new", folder });
  await expect(page.getByRole("textbox", { name: "Message" })).toBeEnabled();
}

for (const width of [420, 1200]) {
  test(`Memory at ${width}×480: a 500-character note fits, edits and restores focus`, async ({ page }) => {
    await chat(page, width);
    if (width === 420) await page.getByRole("button", { name: /show sidebar/i }).click();
    const memory = page.getByRole("button", { name: "Memory", exact: true });
    await memory.click();
    expect(await argsOf(page, "memory_list")).toEqual({ folder: null });
    await settle(page, "memory_list", true, listing([sample]));
    await expect(page.getByRole("tab")).toHaveCount(1);
    await expect(page.getByRole("textbox", { name: "Message" })).toHaveCount(0);
    if (width === 1200) {
      await page.keyboard.press("Meta+Backslash");
      await expect(page.locator("nav.chats")).toHaveCount(0);
      await page.keyboard.press("Meta+Backslash");
      await expect(memory).toBeVisible();
    }
    const row = page.getByRole("listitem").filter({ hasText: long });
    const bounds = (await row.boundingBox())!;
    expect(bounds.x).toBeGreaterThanOrEqual(0);
    expect(bounds.x + bounds.width).toBeLessThanOrEqual(width);
    await row.hover();
    await row.getByRole("button", { name: "More for this memory" }).click();
    await page.getByRole("menuitem", { name: "Edit" }).click();
    const field = page.getByRole("textbox", { name: "Memory" });
    await expect(field).toBeFocused();
    await expect(field).toHaveValue(long);
    await expect(field).toHaveCSS("overflow-y", "auto");
    expect(await field.evaluate((element) => {
      element.scrollTop = element.scrollHeight;
      return element.scrollTop;
    })).toBeGreaterThan(0);
    await expect(page.getByText("500 / 500")).toBeVisible();
    const save = page.getByRole("button", { name: "Save", exact: true });
    const rect = (await save.boundingBox())!;
    expect(rect.y).toBeGreaterThanOrEqual(40);
    expect(rect.y + rect.height).toBeLessThanOrEqual(480);
    expect(rect.height).toBe(28);
    await field.fill(long + "W");
    await expect(save).toBeDisabled();
    await field.fill("Keep\nshort notes");
    await field.press("Enter");
    expect(await argsOf(page, "memory_edit")).toEqual({ folder: null, id: "sample", text: "Keep short notes" });
    await settle(page, "memory_edit", true, note("sample", "Keep short notes"));
    const updated = page.getByRole("listitem").filter({ hasText: "Keep short notes" });
    const updatedEdit = updated.getByRole("button", { name: "More for this memory" });
    await expect(updatedEdit).toBeFocused();
    await expect(updatedEdit).toHaveCSS("outline-width", "1px");
    await expect(updatedEdit).toHaveCSS("outline-offset", "-1px");
    await expect(page.getByText("16 of 8,192 bytes")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(memory).toBeFocused();
    await expect(page.getByRole("heading", { name: "Memory", exact: true })).toHaveCount(0);
    if (width === 420) {
      await page.keyboard.press("Escape");
      await expect(page.getByRole("button", { name: /show sidebar/i })).toBeFocused();
    }
  });

  for (const action of ["click Close", "Escape on Close", "Escape in Search"]) {
    test(`Memory at ${width}×480: ${action} closes Search and restores focus`, async ({ page }) => {
      await chat(page, width);
      if (width === 420) await page.getByRole("button", { name: /show sidebar/i }).click();
      const memory = page.getByRole("button", { name: "Memory", exact: true });
      await memory.click();
      await settle(page, "memory_list", true, listing([]));
      await page.keyboard.press("Meta+f");
      const search = page.getByRole("searchbox", { name: "Search bots and chats" });
      await expect(search).toBeFocused();

      const close = page.getByRole("button", { name: "Close Memory" });
      if (action === "Escape in Search") {
        await search.press("Escape");
      } else {
        // At 420 px the drawer makes Memory inert. Hide the drawer while Search is still open.
        if (width === 420) await page.keyboard.press("Meta+Backslash");
        if (action === "click Close") await close.click();
        else await close.press("Escape");
      }

      await expect(search).not.toBeFocused();
      await expect(memory).toBeFocused();
      await expect(page.getByRole("heading", { name: "Memory", exact: true, includeHidden: true }))
        .toHaveCount(action === "Escape in Search" ? 1 : 0);
      await expect(memory).toHaveAttribute("data-ring", action === "click Close" ? "off" : "on");
      if (action === "click Close") {
        await expect(memory).toHaveCSS("outline-style", "none");
        await page.keyboard.press("ArrowRight");
      }
      await expect(memory).toHaveCSS("outline-width", "1px");
      await expect(memory).toHaveCSS("outline-offset", "-1px");
    });
  }
}

test("folder Memory opens on its own scope, uses the Rust preview and forgets Undo on tab change", async ({ page }) => {
  await chat(page, 1200, path);
  await page.locator("button.folder").click();
  await page.getByRole("menuitem", { name: "Memory for demo-app…" }).click();
  expect(await argsOf(page, "memory_list")).toEqual({ folder: path });
  const n = note("folder-note", "Run unit tests before sending changes.");
  await settle(page, "memory_list", true, listing([n]));
  const folder = page.getByRole("tab", { name: "demo-app" });
  await expect(folder).toHaveAttribute("aria-selected", "true");
  await page.getByText("What a new chat sees in demo-app").click();
  expect(await argsOf(page, "memory_preview")).toEqual({ folder: path, chat: "new" }); // S33 I34: from a chat, so the chat too
  const label = "Your Codex file ~/.codex/AGENTS.override.md · read-only here";
  await settle(page, "memory_preview", true, {
    notes: "Notes as formatted in Rust",
    codexFile: { name: "AGENTS.override.md", state: "sent", text: "Sample instruction. <b>Plain text.</b>", cut: true },
    codexDir: "~/.codex",
    claudeFile: { name: "CLAUDE.md", state: "missing", text: null, cut: false },
  });
  await expect(page.getByText("Notes as formatted in Rust")).toBeVisible();
  await expect(page.getByText(label)).toBeVisible();
  await expect(page.getByText("Sample instruction. <b>Plain text.</b>", { exact: false })).toBeVisible();
  await expect(page.getByText("… (cut at 32 KiB)")).toBeVisible();
  await page.getByRole("button", { name: "More for this memory" }).click();
  await page.getByRole("menuitem", { name: "Delete" }).click();
  expect(await argsOf(page, "memory_delete")).toEqual({ folder: path, id: n.id });
  await settle(page, "memory_delete", true);
  const undo = page.getByRole("button", { name: "Undo" });
  await expect(undo).toBeFocused();
  await expect(undo).toHaveCSS("outline-style", "none");
  await undo.click();
  expect(await argsOf(page, "memory_restore")).toEqual({ folder: path, text: n.text, at: 0 });
  await settle(page, "memory_restore", true, { ...n, id: "restored" });
  await expect(page.getByText(n.text, { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "More for this memory" }).click();
  await page.getByRole("menuitem", { name: "Delete" }).click();
  await settle(page, "memory_delete", true);
  await folder.focus();
  await page.keyboard.press("ArrowLeft");
  expect(await argsOf(page, "memory_list")).toEqual({ folder: null });
  await settle(page, "memory_list", true, listing([]));
  await expect(page.getByRole("tab", { name: "All chats" })).toBeFocused();
  await expect(undo).toHaveCount(0);
  await page.getByRole("button", { name: "Close Memory" }).click();
  await expect(page.getByRole("button", { name: "Memory", exact: true })).toBeFocused();
  await page.getByRole("button", { name: "Memory", exact: true }).click();
  expect(await argsOf(page, "memory_list")).toEqual({ folder: path });
});

test("failed memory writes leave the draft or note in place and show fixed error copy", async ({ page }) => {
  await chat(page, 1200);
  await page.getByRole("button", { name: "Memory", exact: true }).click();
  const saved = note("note", "Reply in Thai.");
  await settle(page, "memory_list", true, listing([saved]));
  await page.getByRole("button", { name: "Add a memory" }).click();
  const field = page.getByRole("textbox", { name: "Memory" });
  await field.fill("sample refused draft");
  await field.press("Enter");
  await settle(page, "memory_add", false, { kind: "secret_detected", message: "do not echo this diagnostic" });
  await expect(field).toHaveAttribute("aria-invalid", "true");
  await expect(field).toHaveValue("sample refused draft");
  await expect(page.getByRole("alert")).toHaveText(/This looks like a key or token/);
  await expect(page.getByText("do not echo this diagnostic")).toHaveCount(0);
  await field.fill("Keep this new draft.");
  await field.press("Enter");
  await settle(page, "memory_add", false, { kind: "memory_unsafe", message: "/private/path" });
  await expect(page.getByRole("alert")).toContainText("Couldn’t save the memory");
  await expect(page.getByText("/private/path")).toHaveCount(0);
  await expect(field).toHaveValue("Keep this new draft.");
  await page.getByRole("button", { name: "Try again" }).click();
  expect(await argsOf(page, "memory_add")).toEqual({ folder: null, text: "Keep this new draft." });
  await settle(page, "memory_add", false, { kind: "memory_store_full" });
  await expect(page.getByText(/all memory is full/)).toBeVisible();
  await field.press("Escape");
  await page.getByRole("button", { name: "More for this memory" }).click();
  await page.getByRole("menuitem", { name: "Delete" }).click();
  await settle(page, "memory_delete", false, { kind: "memory_unsafe" });
  await expect(page.getByRole("button", { name: "Undo" })).toHaveCount(0);
  await expect(page.getByText(saved.text, { exact: true })).toBeVisible();
});

test("a full scope still permits shortening, and restricted Codex files show a warning without their text", async ({ page }) => {
  await chat(page, 1200);
  await page.getByRole("button", { name: "Memory", exact: true }).click();
  const full = Array.from({ length: 16 }, (_, i) => note(`full-${i}`, "n".repeat(500)));
  await settle(page, "memory_list", true, listing([...full, note("last", "a".repeat(192))]));
  await expect(page.getByText(/8,192 of 8,192 bytes · full/)).toBeVisible();
  await expect(page.getByRole("button", { name: "Add a memory" })).toBeDisabled();
  await page.getByRole("button", { name: "More for this memory" }).first().click();
  await page.getByRole("menuitem", { name: "Edit" }).click();
  const field = page.getByRole("textbox", { name: "Memory" });
  await field.fill("Shorter");
  await field.press("Enter");
  await settle(page, "memory_edit", true, note("full-0", "Shorter"));
  await expect(page.getByText("7,699 of 8,192 bytes")).toBeVisible();
  await expect(page.getByRole("button", { name: "Add a memory" })).toBeEnabled();

  const preview = page.getByText("What a new chat sees in a text-only chat");
  for (const [problem, label] of [["link", "symbolic link"], ["permissions", "permissions"], ["unreadable", "unreadable"]]) {
    await preview.click();
    await settle(page, "memory_preview", true, {
      notes: "Notes",
      codexFile: { name: "AGENTS.md", state: problem, text: null, cut: false },
      claudeFile: { name: "CLAUDE.md", state: problem, text: null, cut: false },
    });
    await expect(page.getByText(`Can’t be shown here (${label}). Codex may still read it.`)).toBeVisible();
    await expect(page.getByText("content is unavailable")).toHaveCount(0);
    await preview.click();
  }
});

test("a real Tab or Shift+Tab in the ⋯ menu closes it and focus lands on that row's ⋯ (not further away)", async ({ page }) => {
  await chat(page, 1200);
  await page.getByRole("button", { name: "Memory", exact: true }).click();
  await settle(page, "memory_list", true, listing([note("a", "Reply in Thai."), note("b", "Tabs, not spaces.")]));
  const more = page.getByRole("button", { name: "More for this memory" });
  for (const key of ["Tab", "Shift+Tab"]) {
    await more.first().click();
    await expect(page.getByRole("menu")).toBeVisible();
    await page.keyboard.press(key);
    await expect(page.getByRole("menu")).toHaveCount(0);
    await expect(more.first()).toBeFocused();
  }
});
