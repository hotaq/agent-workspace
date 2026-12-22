import { act } from "react";
import { createRoot } from "react-dom/client";
import { expect, test, vi } from "vitest";
import type { Api } from "../chat/chat.ts";
import { click, dom, fakeHub, key, mountShell, row, send, setNarrow, shell, useHarness } from "../../lib/test/chat-harness.tsx";
import { MemoryPage } from "./MemoryPage.tsx";

useHarness();

test("a folder list that arrives after switching to All chats never populates the other scope", async () => {
  const folder = "/sample/demo-app";
  const waits = Promise.withResolvers<unknown>();
  const list = (text: string) => ({ notes: [{ id: "same", text, updatedAt: 0 }], bytes: text.length, limit: 8192 });
  const none = { notes: [], bytes: 0, limit: 8192 };
  const lists = [waits.promise, Promise.resolve(list("All chat note"))];
  const invoke = vi.fn(async (command: string) => (command === "memory_model_list" ? none : lists.shift()) as never);
  const api: Api = { invoke, listen: async () => () => {} };
  const host = document.createElement("div");
  document.body.appendChild(host);
  const root = createRoot(host);
  try {
    await act(async () => root.render(<MemoryPage api={api} folder={folder} behind={false} onClose={() => {}} />));
    await click(host.querySelector('[role="tab"]'));
    await act(async () => waits.resolve(list("Former folder note")));
    expect(invoke.mock.calls.filter(([command]) => command === "memory_list")).toEqual([["memory_list", { folder }], ["memory_list", { folder: null }]]);
    expect(host.querySelector('[role="tabpanel"]')?.textContent).toContain("All chat note");
    expect(host.querySelector('[role="tabpanel"]')?.textContent).not.toContain("Former folder note");
  } finally {
    await act(async () => root.unmount());
    host.remove();
  }
});

for (const route of ["switch tabs", "close and reopen"]) {
  test(`Memory waits for a delete before listing again after ${route}`, async () => {
    const hub = fakeHub();
    const host = await mountShell(hub);
    const { $ } = dom(host);
    await hub.resolve("chat_list");
    await hub.resolve("chat_new", undefined, { chat: "made", folder: "/sample/demo-app" });
    await click($(".memory-entry"));
    await hub.resolve("memory_list", undefined, {
      notes: [{ id: "local", text: "Deleted memory sample", updatedAt: 0 }], bytes: 19, limit: 8192,
    });
    await click($('button[aria-label="More for this memory"]'));
    await click($('.menu [role="menuitem"]:last-child'));
    if (route === "switch tabs") {
      await click($('[role="tab"]:first-child'));
      await click($('[role="tab"]:last-child'));
    } else {
      await click($(".memory-close"));
      await click($(".memory-entry"));
    }
    expect(hub.count("memory_list")).toBe(1);

    await hub.resolve("memory_delete");
    if (route === "switch tabs") await hub.resolve("memory_list", undefined, { notes: [], bytes: 0, limit: 8192 });
    await hub.resolve("memory_list", undefined, { notes: [], bytes: 0, limit: 8192 });
    expect($('[role="tabpanel"]')?.textContent).toContain("0 of 8,192 bytes");
    expect($('[role="tabpanel"]')?.textContent).not.toContain("Deleted memory sample");
    expect($(".undo")).toBeNull();
  });
}

test("the narrow chat header receives focus after closing Memory and then the drawer", async () => {
  setNarrow(true);
  const { $, hub } = await shell();
  await click($(".list-toggle"));
  await click($(".memory-entry"));
  await hub.resolve("memory_list", undefined, { notes: [], bytes: 0, limit: 8192 });
  await click($(".memory-close"));
  const memory = $(".memory-entry")!;
  expect(document.activeElement).toBe(memory);
  await key(memory, { key: "Escape" });
  expect($("nav.chats")).toBeNull();
  expect(document.activeElement).toBe($(".list-toggle"));
});

test("a reply that ends behind Memory is unread until the chat is displayed again", async () => {
  const { $, hub, rowOf, boxOf, marks } = await shell([row("a")]);
  await click(rowOf("a"));
  await hub.resolve("chat_open", "a");
  await send(boxOf("a"), "Sample question");
  await click($(".memory-entry"));
  await hub.resolve("chat_send", "a", "Sample answer");
  expect($(".bot-row")!.getAttribute("data-unread")).toBe("true"); // the Default row: the chats are covered by Memory
  await click($(".memory-close"));
  expect(marks()).toEqual([]);
  expect($(".bot-row")!.hasAttribute("data-unread")).toBe(false);
});

test("the preview shows each owner file's state and never the text of a Claude file it doesn't send", async () => {
  const notes = { notes: [], bytes: 0, limit: 8192 };
  const sample = "Sample line\n@docs/sample.md";
  const file = (state: string, over: Record<string, unknown> = {}) => ({ name: "CLAUDE.md", state, text: null, cut: false, ...over });
  const cases: [Record<string, unknown>, string][] = [
    [file("missing"), "There’s no file here, so nothing from it is sent."],
    [file("empty"), "The file is empty, so nothing from it is sent."],
    [file("link"), "Not sent: it’s a symbolic link."],
    [file("permissions"), "Not sent: its permissions let other users change it."],
    [file("unreadable"), "Not sent: Thoth couldn’t read it."],
    [file("too_long"), "Not sent: it’s longer than 32 KiB."],
    [file("secret"), "Not sent: it looks like it holds a key or password."],
    [file("sent", { text: sample }), "Sent to Claude in every new chat."],
  ];
  for (const [claudeFile, line] of cases) {
    const sent = claudeFile.state === "sent";
    const preview = { notes: "", codexFile: { name: "AGENTS.md", state: "link", text: null, cut: false }, codexDir: "/opt/sample/codex-home", claudeFile };
    const invoke = vi.fn(async (command: string) => command === "memory_list" || command === "memory_model_list" ? notes : preview);
    const host = document.createElement("div");
    document.body.appendChild(host);
    const root = createRoot(host);
    try {
      await act(async () => root.render(<MemoryPage api={{ invoke, listen: async () => () => {} } as Api} folder={null} behind={false} onClose={() => {}} />));
      const sees = host.querySelector<HTMLDetailsElement>("details.sees")!;
      await act(async () => { sees.open = true; sees.dispatchEvent(new Event("toggle")); });
      const text = sees.textContent ?? "";
      expect(text).toContain(line);
      expect(text).toContain("Can’t be shown here (symbolic link). Codex may still read it.");
      expect(text, "the heading names the folder that was read").toContain("Your Codex file /opt/sample/codex-home/AGENTS.md");
      expect(text).not.toContain("~/.codex/AGENTS.md");
      expect(text.includes("Sample line"), line).toBe(sent);
      expect(text.includes("Lines starting with @"), line).toBe(sent);
      expect(sees.querySelector(".mem-file-line.warn") !== null, line).toBe(line.startsWith("Not sent"));
    } finally {
      await act(async () => root.unmount());
      host.remove();
    }
  }
});
