// S8 and S9 web tests: the chat list, the drawer, marks, the cap, search. The seeded tests are in chats.s8seeded and
// chat-search-seeded-a / -b run side by side; their test harness is lib/test/chat-harness.tsx.
// A fake Tauri stands in for Rust; never real Codex.
import { readFileSync } from "node:fs";
import { act } from "react";
import { describe, expect, test, vi } from "vitest";
import { EMPTY_LIST, MAX_PANES, scopedApi } from "./Chats.tsx";
import { NEW_ROW, chatsPanel, moreOf } from "../lib/test/chat-harness.tsx";
import { archivedChats } from "../features/chats/ManageChat.tsx";
import { NOT_SAVED, PIECE, type Api, type HistoryTurn } from "../features/chat/chat.ts";
import { round } from "../lib/test/chat-schedule.ts";
import { FAILED_NOTE } from "../features/chats/search.ts";
import { T } from "../copy/strings.ts";
import { B } from "../copy/bots.ts";
import { NO_FOLDERS, NO_MATCH, at, click, dom, fakeHub, field, fieldOf, key, many, mountShell, notes, pageOf, pagedShell, pending, row, sameBatch, savedShown, send, setNarrow, shell, statusOf, type, typeIn, useHarness } from "../lib/test/chat-harness.tsx";

useHarness();

describe("S12 saved chat management", () => {
  test("the Archived count includes paged text and folder chats", async () => {
    const invoke = vi.fn()
      .mockResolvedValueOnce({ chats: [row("folder", 1)], partial: false })
      .mockResolvedValueOnce({ chats: [row("text-1", 0)], next: "more" })
      .mockResolvedValueOnce({ chats: [row("text-2", 2)], next: null });
    const archived = await archivedChats({ invoke, listen: async () => () => {} });
    expect(archived.rows.map((r) => r.chat)).toEqual(["text-1", "folder", "text-2"]);
    expect(invoke.mock.calls).toEqual([
      ["chat_folders", { archived: true }],
      ["chat_list", { archived: true }],
      ["chat_list", { archived: true, cursor: "more" }],
    ]);
    expect(archived.partial).toBe(false);
  });

  test("⌘⌫ opens the named confirm, Enter cancels by default and the confirmed delete focuses the neighbor", async () => {
    const screen = await shell([row("a", 0, "One chat"), row("b", 1, "Next chat")]);
    const a = screen.rowOf("One chat")!;
    a.focus();
    await key(a, { key: "Backspace", metaKey: true });
    const dialog = screen.$('[role="alertdialog"]')!;
    const [cancel, remove] = dialog.querySelectorAll("button");
    expect(dialog.textContent).toContain("One chat");
    expect(document.activeElement).toBe(cancel);
    expect(cancel.dataset.ring).toBe("off");
    await key(cancel, { key: "Shift" });
    expect(cancel.dataset.ring).toBe("on");
    await key(cancel, { key: "Enter" });
    expect(screen.hub.count("chat_delete")).toBe(0);
    expect(document.activeElement).toBe(a);

    await key(a, { key: "Backspace", metaKey: true });
    const [cancelAgain, removeAgain] = screen.$('[role="alertdialog"]')!.querySelectorAll("button");
    await key(cancelAgain, { key: "Tab" });
    expect(document.activeElement).toBe(removeAgain);
    await click(removeAgain);
    expect(screen.hub.calls.at(-1)).toEqual(["chat_delete", { chat: "a", archived: false }]);
    await screen.hub.resolve("chat_delete", "a");
    expect(screen.rowOf("One chat")).toBeNull();
    expect(document.activeElement).toBe(screen.rowOf("Next chat"));
    expect(remove.textContent).toBe("Delete");
  });

  test("S18 L4: a chat that moved to Claude shows both logos in its row", async () => {
    const screen = await shell([{ ...row("a", 0, "Moved chat"), now: "claude" }, row("b", 1, "Plain chat")]);
    const marks = (title: string) => [...screen.rowOf(title)!.querySelectorAll("svg[data-engine]")].map((m) => m.getAttribute("data-engine"));
    expect(marks("Moved chat")).toEqual(["codex", "claude"]);
    expect(marks("Plain chat")).toEqual(["codex"]);
  });

  test("S18 L4 (I7): a delete that Codex did not list a part of still removes the row, and the list says so", async () => {
    const screen = await shell([row("a", 0, "One chat"), row("b", 1, "Next chat")]);
    const a = screen.rowOf("One chat")!;
    a.focus();
    await key(a, { key: "Backspace", metaKey: true });
    const [, remove] = screen.$('[role="alertdialog"]')!.querySelectorAll("button");
    await click(remove);
    await screen.hub.reject("chat_delete", "a", "not_listed");
    expect(screen.rowOf("One chat")).toBeNull();
    expect(screen.$('[role="status"].list-note')!.textContent).toBe(T.manage.notListed);
  });

  test("F2 renames the open chat, then Archive and Unarchive move the row between lists", async () => {
    const screen = await shell([row("a", 0, "Old name")]);
    const a = screen.rowOf("Old name")!;
    await click(a);
    await screen.hub.resolve("chat_open", "a");
    await key(screen.rowOf("Old name")!, { key: "F2" }); // picking a chat closed the panel
    const rename = screen.$<HTMLInputElement>("input.rename")!;
    expect(document.activeElement).toBe(rename);
    await typeIn(rename, "New name");
    await key(rename, { key: "Enter" });
    await screen.hub.resolve("chat_rename", "a", "New name");
    expect(screen.rowOf("New name")?.getAttribute("aria-current")).toBe("true");
    await type(screen.boxOf("a"), "Unsent draft");
    await click(screen.$(".row-more"));
    await click([...screen.host.querySelectorAll('[role="menuitem"]')].find((el) => el.textContent === "Archive") ?? null);
    await screen.hub.resolve("chat_archive", "a");
    expect(screen.rowOf("New name")).toBeNull();
    expect(screen.pane("a")).toBeNull();
    await click(chatsPanel(screen.host)!.querySelector(".archived-row"));
    expect(screen.rowOf("New name")).not.toBeNull();
    await click(screen.$(".row-more"));
    await click([...screen.host.querySelectorAll('[role="menuitem"]')].find((el) => el.textContent === "Unarchive") ?? null);
    await screen.hub.resolve("chat_unarchive", "a");
    expect(screen.rowOf("New name")).toBeNull();
    await click(screen.$(".back"));
    expect(screen.rowOf("New name")).not.toBeNull();
    await click(screen.rowOf("New name"));
    await screen.hub.resolve("chat_open", "a");
    expect(screen.boxOf("a").value).toBe("Unsent draft");
  });

  test("archiving the open chat keeps the neighbor focused after the replacement is ready", async () => {
    const screen = await shell([row("a"), row("b", 1)]);
    await click(screen.rowOf("a"));
    await screen.hub.resolve("chat_open", "a");
    await click(chatsPanel(screen.host)!.querySelector('[data-managed-chat="a"] .row-more'));
    await click([...screen.host.querySelectorAll('[role="menuitem"]')].find((el) => el.textContent === "Archive") ?? null);
    await screen.hub.resolve("chat_archive", "a");
    expect(document.activeElement).toBe(screen.rowOf("b"));
    await screen.hub.resolve("chat_new");
    expect(document.activeElement).toBe(screen.rowOf("b"));
  });

  test("a late archive does not take focus from another chat's composer", async () => {
    const screen = await shell([row("a"), row("b", 1)]);
    await click(screen.rowOf("a"));
    await screen.hub.resolve("chat_open", "a");
    await click(chatsPanel(screen.host)!.querySelector('[data-managed-chat="a"] .row-more'));
    await click([...screen.host.querySelectorAll('[role="menuitem"]')].find((el) => el.textContent === "Archive") ?? null);
    await click(screen.rowOf("b"));
    await screen.hub.resolve("chat_open", "b");
    screen.boxOf("b").focus();
    await screen.hub.resolve("chat_archive", "a");
    expect(document.activeElement).toBe(screen.boxOf("b"));
  });

  test("⌘⌫ still explains Delete is unavailable while its chat is busy", async () => {
    const screen = await shell([row("a")]);
    await click(screen.rowOf("a"));
    await screen.hub.resolve("chat_open", "a");
    await send(screen.boxOf("a"), "Hello");
    const target = screen.rowOf("a")!;
    target.focus();
    await key(target, { key: "Backspace", metaKey: true });
    const dialog = screen.$('[role="alertdialog"]')!;
    expect(dialog.textContent).toContain(T.manage.busy);
    expect(dialog.querySelector<HTMLButtonElement>(".danger")!.disabled).toBe(true);
    expect(document.activeElement).toBe(dialog.querySelector(".quiet"));
    expect(screen.hub.count("chat_delete")).toBe(0);
    await screen.hub.resolve("chat_send", "a");
  });
});

describe("the list", () => {
  test.each(["selected Claude", "selecting Claude", "sign-in card", "sign-in waiting"] as const)(
    "New chat starts a text-only draft from %s and releases the abandoned session",
    async (stage) => {
      const hub = fakeHub();
      const host = await mountShell(hub, MAX_PANES, true);
      const { $, boxOf, newRow, pane } = dom(host);
      await hub.resolve("chat_list");
      await hub.resolve("chat_new");
      await hub.resolve("chat_folders", undefined, NO_FOLDERS);
      await click($(".pick-in[aria-haspopup=menu]"));
      if (stage === "selected Claude" || stage === "selecting Claude") {
        await hub.resolve("claude_status", undefined, "ready");
        await click($('[role="tab"][data-provider="claude"]')); // S16: Claude's models are under its mark
        await click([...host.querySelectorAll('[role="menuitemradio"]')].find((item) => item.textContent?.includes("Haiku")) ?? null);
        if (stage === "selected Claude") await hub.resolve("chat_new", undefined, { chat: "claude-1" });
      } else {
        await hub.resolve("claude_status", undefined, "signed_out");
        await click($('[role="tab"][data-provider="claude"]')); // S16: Claude's models are under its mark
        await click($('[data-claude="out"]'));
        if (stage === "sign-in waiting") await click($('[data-sign-in] .act'));
      }

      const oldPane = pane();
      if (stage === "sign-in card") await key(boxOf(), { key: "n", metaKey: true });
      else await click(newRow());
      expect(pane()).not.toBe(oldPane);
      expect(hub.calls.at(-1)).toEqual(["chat_new", undefined]);

      if (stage === "selecting Claude") await hub.resolve("chat_new", undefined, { chat: "claude-1" });
      if (stage === "selected Claude" || stage === "selecting Claude") {
        expect(hub.calls.filter(([cmd, args]) => cmd === "chat_release" && args?.chat === "claude-1")).toHaveLength(1);
      } else if (stage === "sign-in waiting") {
        expect(hub.count("claude_cancel_sign_in")).toBe(1);
        await hub.resolve("claude_cancel_sign_in");
        await hub.resolve("claude_sign_in", undefined, "signed_out");
      }
      await hub.resolve("chat_new");
      expect(boxOf().placeholder).toBe("Ask Codex");
      expect(boxOf().disabled).toBe(false);
      expect($("[data-sign-in]")).toBeNull();
      await click($(".pick-in[aria-haspopup=menu]"));
      await hub.resolve("claude_status", undefined, "ready");
      await click($('[role="tab"][data-provider="claude"]')); // S16: Claude's models are under its mark
      expect([...host.querySelectorAll('[role="menuitemradio"]')].some((item) => item.textContent?.includes("Haiku"))).toBe(true);
    },
  );

  test("a Claude chat keeps its composer and gets a named engine row on its first reply", async () => {
    const hub = fakeHub();
    const host = await mountShell(hub, MAX_PANES, true);
    const { $, boxOf, rowsShown, rowOf } = dom(host);
    await hub.resolve("chat_list");
    await hub.resolve("chat_new");
    await hub.resolve("chat_folders", undefined, NO_FOLDERS);
    await click($(".pick-in[aria-haspopup=menu]"));
    await hub.resolve("claude_status", undefined, "ready");
    await click($('[role="tab"][data-provider="claude"]')); // S16: Claude's models are under its mark
    await click([...host.querySelectorAll('[role="menuitemradio"]')].find((item) => item.textContent?.includes("Haiku")) ?? null);
    await hub.resolve("chat_new", undefined, { chat: "claude-1" });

    expect(boxOf().placeholder).toBe("Ask Claude");
    expect(host.querySelector(`label[for="${boxOf().id}"]`)?.textContent).toBe("Message Claude");
    expect([...host.querySelectorAll("button")].some((button) => button.textContent === "Close Claude session")).toBe(false);
    expect(rowsShown()).toHaveLength(0);
    await send(boxOf(), "First Claude question");
    expect(rowsShown()).toHaveLength(0);
    await hub.piece({ chat: "claude-1", turn: 1, item: "first", text: "First answer" });
    const row = rowOf("First Claude question");
    expect(row?.querySelector('svg[role="img"][data-engine="claude"]')?.getAttribute("aria-label")).toBe("Claude");
    expect(row?.getAttribute("aria-current")).toBe("true");
  });

  test.each(["claude first", "codex first"] as const)(
    "unlocks the model picker while an empty Codex chat is starting (%s) and releases the abandoned Codex chat",
    async (order) => {
      const hub = fakeHub();
      const host = await mountShell(hub, MAX_PANES, true);
      const { $, boxOf } = dom(host);
      await hub.resolve("chat_list");
      await hub.resolve("chat_folders", undefined, NO_FOLDERS);
      expect(hub.pending.filter((p) => p.cmd === "chat_new")).toHaveLength(1);

      // Picker is already openable while Codex chat_new is still pending
      await click($(".pick-in[aria-haspopup=menu]"));
      await hub.resolve("claude_status", undefined, "ready");
      await click($('[role="tab"][data-provider="claude"]'));
      await click([...host.querySelectorAll('[role="menuitemradio"]')].find((item) => item.textContent?.includes("Haiku")) ?? null);
      expect(hub.pending.filter((p) => p.cmd === "chat_new")).toHaveLength(2);

      const settleNew = async (claude: boolean, value: unknown) => {
        const idx = hub.pending.findIndex((p) => p.cmd === "chat_new" && (p.args.engine === "claude") === claude);
        expect(idx).toBeGreaterThanOrEqual(0);
        const [call] = hub.pending.splice(idx, 1);
        await act(async () => call!.resolve(value));
      };
      if (order === "claude first") {
        await settleNew(true, { chat: "claude-1" });
        expect(boxOf().placeholder).toBe("Ask Claude");
        await settleNew(false, { chat: "codex-1" });
      } else {
        await settleNew(false, { chat: "codex-1" });
        await settleNew(true, { chat: "claude-1" });
      }

      expect(boxOf().placeholder).toBe("Ask Claude");
      expect($("header .status")!.textContent).toContain("Claude · Ready");
      expect(hub.count("chat_check_account")).toBe(0);
      expect(hub.calls.filter(([cmd, args]) => cmd === "chat_release" && args?.chat === "codex-1")).toHaveLength(1);
    },
  );

  test("leaving a starting pane while both Codex and Claude chat_new are in flight releases both chats", async () => {
    const hub = fakeHub();
    const host = await mountShell(hub, MAX_PANES, true);
    const { $, rowOf } = dom(host);
    await hub.resolve("chat_list", undefined, { chats: [row("a")], next: null });
    await hub.resolve("chat_folders", undefined, NO_FOLDERS);
    await click($(".pick-in[aria-haspopup=menu]"));
    await hub.resolve("claude_status", undefined, "ready");
    await click($('[role="tab"][data-provider="claude"]'));
    await click([...host.querySelectorAll('[role="menuitemradio"]')].find((item) => item.textContent?.includes("Haiku")) ?? null);

    await click(rowOf("a"));
    await hub.resolve("chat_open", "a");
    await hub.resolve("chat_new", undefined, { chat: "codex-1" });
    await hub.resolve("chat_new", undefined, { chat: "claude-1" });
    expect(hub.calls.filter(([cmd, args]) => cmd === "chat_release" && args?.chat === "codex-1")).toHaveLength(1);
    expect(hub.calls.filter(([cmd, args]) => cmd === "chat_release" && args?.chat === "claude-1")).toHaveLength(1);
  });

  test("if picking Claude while starting fails, the cancelled Codex start is released and a fresh Codex chat starts", async () => {
    const hub = fakeHub();
    const host = await mountShell(hub, MAX_PANES, true);
    const { $, boxOf } = dom(host);
    await hub.resolve("chat_list");
    await hub.resolve("chat_folders", undefined, NO_FOLDERS);
    await click($(".pick-in[aria-haspopup=menu]"));
    await hub.resolve("claude_status", undefined, "ready");
    await click($('[role="tab"][data-provider="claude"]'));
    await click([...host.querySelectorAll('[role="menuitemradio"]')].find((item) => item.textContent?.includes("Haiku")) ?? null);

    const claudeIdx = hub.pending.findIndex((p) => p.cmd === "chat_new" && p.args.engine === "claude");
    const [claudeCall] = hub.pending.splice(claudeIdx, 1);
    await act(async () => claudeCall!.reject({ kind: "claude_max_chats", message: "full" }));
    expect($(".blank")?.textContent).toContain(T.claude.closed.full.title);

    // Original cancelled Codex chat resolves late and is released; the recovery chat_new stays live
    const codexIdx = hub.pending.findIndex((p) => p.cmd === "chat_new");
    const [codexCall] = hub.pending.splice(codexIdx, 1);
    await act(async () => codexCall!.resolve({ chat: "codex-old" }));
    expect(hub.calls.filter(([cmd, args]) => cmd === "chat_release" && args?.chat === "codex-old")).toHaveLength(1);

    await hub.resolve("chat_new", undefined, { chat: "codex-fresh" });
    expect(boxOf().placeholder).toBe("Ask Codex");
    expect(hub.has("chat_check_account", "codex-fresh")).toBe(true);
  });

  test("a superseded Codex chat_new rejecting after switching to Claude shows no error (Tester gap W4)", async () => {
    const hub = fakeHub();
    const host = await mountShell(hub, MAX_PANES, true);
    const { $, boxOf } = dom(host);
    await hub.resolve("chat_list");
    await hub.resolve("chat_folders", undefined, NO_FOLDERS);

    await click($(".pick-in[aria-haspopup=menu]"));
    await hub.resolve("claude_status", undefined, "ready");
    await click($('[role="tab"][data-provider="claude"]'));
    await click([...host.querySelectorAll('[role="menuitemradio"]')].find((item) => item.textContent?.includes("Haiku")) ?? null);

    const claudeIdx = hub.pending.findIndex((p) => p.cmd === "chat_new" && p.args.engine === "claude");
    const [claudeCall] = hub.pending.splice(claudeIdx, 1);
    await act(async () => claudeCall!.resolve({ chat: "claude-1" }));

    const codexIdx = hub.pending.findIndex((p) => p.cmd === "chat_new");
    const [codexCall] = hub.pending.splice(codexIdx, 1);
    await act(async () => codexCall!.reject({ kind: "not_signed_in" }));

    expect(host.querySelector(".err")).toBeNull();
    expect($("header .status")!.textContent).toContain("Claude · Ready");
    expect(boxOf().placeholder).toBe("Ask Claude");
  });

  test("launch: the list and a new empty chat; nothing is resumed; the new chat is the ✎ row, current", async () => {
    const hub = fakeHub();
    const host = await mountShell(hub);
    expect(hub.calls.map(([c]) => c).sort()).toEqual(["chat_folders", "chat_list", "chat_new"]); // S10: saved folder chats too
    await hub.resolve("chat_list", undefined, { chats: [], next: null });
    await hub.resolve("chat_new");
    const { rowsShown, newRow, $ } = dom(host);
    expect(rowsShown()).toEqual([]);
    expect(newRow()!.getAttribute("aria-current")).toBe("true"); // the new chat is the ✎ New chat row (S9)
    expect(newRow()!.textContent).toBe(T.list.newChat + T.list.newChatKeys);
    expect(chatsPanel(host)!.textContent).not.toContain(EMPTY_LIST); // not while the folder chats are still asked for (Tester T3, #80)
    await hub.resolve("chat_folders", undefined, { chats: [], partial: false });
    expect(chatsPanel(host)!.textContent).toContain(EMPTY_LIST); // no saved chat yet
    expect(hub.count("chat_open")).toBe(0);
    expect($("main")!.textContent).toContain(T.emptySaved);
  });

  test("rows: first question only (no time, UX/UI B), groups Today / Yesterday / Earlier in Rust's order; plain buttons", async () => {
    const { rowsShown, host } = await shell([row("a", 0, "วันนี้ถาม"), row("b", 1, "เมื่อวานถาม"), row("c", 5, "เก่า")]);
    expect([...chatsPanel(host)!.querySelectorAll("h3")].map((h) => h.textContent)).toEqual([T.list.group.today, T.list.group.yesterday, T.list.group.earlier]);
    expect(rowsShown().map((b) => b.textContent)).toEqual(["วันนี้ถาม", "เมื่อวานถาม", "เก่า"]);
    expect(rowsShown().map((b) => [...b.children].map((c) => c.className))).toEqual([["ico eng", "title"], ["ico eng", "title"], ["ico eng", "title"]]); // the engine icon (S15 spec 4); no mark, no end
    expect(rowsShown().every((b) => b.type === "button" && b.tabIndex === 0)).toBe(true);
  });

  test("the empty list says so under the new chat's row, and not once a chat is saved", async () => {
    const { hub, host, rowOf } = await shell([]);
    expect(notes(host)).toEqual([EMPTY_LIST]);
    expect(rowOf(NEW_ROW)).not.toBeNull();
    expect(hub.count("chat_list")).toBe(1);
    const { host: full } = await shell([row("a", 0, "ถาม")]);
    expect(chatsPanel(full)!.textContent).not.toContain(EMPTY_LIST);
  });

  test("the list fails: it says so with Try again, which loads it again; unsafe_folder shows its path", async () => {
    const hub = fakeHub();
    const host = await mountShell(hub);
    await hub.reject("chat_list", undefined, "unsafe_folder", { path: "/Users/x/Library/codex-chats" });
    const note = host.querySelector("nav [role=alert]")!;
    expect(note.textContent).toContain("/Users/x/Library/codex-chats");
    expect(note.textContent).not.toContain("SECRET");
    await click(note.querySelector("button"));
    expect(hub.count("chat_list")).toBe(2);
    await hub.resolve("chat_list", undefined, { chats: [], next: null });
    await hub.reject("chat_new", undefined, "unsafe_folder", { path: "/Users/x/Library/codex-chats" });
    const { pane } = dom(host);
    expect(pane()!.querySelector("[role=alert] h2")!.textContent).toBe(T.error.unsafe_folder.title);
    expect(pane()!.querySelector("[role=alert] code.path")!.textContent).toBe("/Users/x/Library/codex-chats");
    await hub.resolve("chat_folders", undefined, { chats: [], partial: false });
    expect(chatsPanel(host)!.textContent).toContain(EMPTY_LIST); // the list still works
  });

  describe("Codex comes back after Restart Codex", () => {
    /** The window as it opens when Codex cannot start: the new chat offers Restart Codex; `listFails` */
    const launch = async (listFails: boolean) => {
      const hub = fakeHub();
      const host = await mountShell(hub);
      if (listFails) await hub.reject("chat_list", undefined, "rpc");
      else await hub.resolve("chat_list", undefined, { chats: [row("a")], next: null });
      await hub.reject("chat_new", undefined, "rpc");
      await hub.resolve("chat_folders", undefined, NO_FOLDERS);
      const restart = () => [...dom(host).pane()!.querySelectorAll("button")].find((b) => b.textContent === T.error.restart)!;
      return { hub, host, restart };
    };

    test("a list that failed is asked for again by itself, once", async () => {
      const { hub, host, restart } = await launch(true);
      expect(host.querySelector("nav [role=alert]")).not.toBeNull();
      await click(restart());
      expect(hub.count("chat_list")).toBe(1); // not before Codex is ready
      await hub.resolve("chat_new");
      expect(hub.count("chat_list")).toBe(2);
      await hub.resolve("chat_list", undefined, { chats: [row("a")], next: null });
      expect(host.querySelector("nav [role=alert]")).toBeNull();
      expect(hub.count("chat_list")).toBe(2);
    });

    test("a list that loaded is not asked for again", async () => {
      const { hub, restart } = await launch(false);
      await click(restart());
      await hub.resolve("chat_new");
      expect(hub.count("chat_list")).toBe(1);
    });

    test("it fails again: no loop, not after a later answer either; Try again stays", async () => {
      const { hub, host, restart } = await launch(true);
      await click(restart());
      await hub.resolve("chat_new");
      await hub.reject("chat_list", undefined, "rpc");
      await send(dom(host).boxOf(), "hi");
      await hub.resolve("chat_send");
      expect(hub.count("chat_list")).toBe(2);
      expect(host.querySelector("nav [role=alert] button")!.textContent).toBe(T.error.retry);
    });
  });

  test("more pages: Show older chats asks for the next page and adds its rows", async () => {
    const hub = fakeHub();
    const host = await mountShell(hub);
    await hub.resolve("chat_list", undefined, { chats: [row("a")], next: "c2" });
    // S10 T3 (Tester #80): no page while the folder chats are asked for
    expect(moreOf(host)!.disabled).toBe(true);
    await click(moreOf(host));
    expect(hub.count("chat_list")).toBe(1);
    await hub.resolve("chat_folders", undefined, { chats: [], partial: false });
    expect(moreOf(host)!.disabled).toBe(false);
    await click(moreOf(host));
    expect(hub.calls.at(-1)).toEqual(["chat_list", { cursor: "c2" }]);
    await hub.resolve("chat_list", undefined, { chats: [row("b", 3)], next: null });
    expect(dom(host).rowsShown().map((b) => b.querySelector(".title")!.textContent)).toEqual(["a", "b"]);
    expect(moreOf(host)).toBeNull();
  });

  test("a new chat gets its row at the top once Codex takes its first turn; switching away from an unsent new chat drops it", async () => {
    const { hub, rowsShown, rowOf, boxOf, newRow } = await shell([row("a")]);
    await click(rowOf("a"));
    expect(rowsShown().map((b) => b.querySelector(".title")!.textContent)).toEqual(["a"]);
    expect(newRow()!.getAttribute("aria-current")).toBeNull(); // the new chat is gone
    expect(hub.calls.filter(([c]) => c === "chat_release")).toEqual([["chat_release", { chat: "made-1" }]]);
    await hub.resolve("chat_open", "a");
    await click(newRow());
    await hub.resolve("chat_new");
    expect(newRow()!.getAttribute("aria-current")).toBe("true");
    await send(boxOf(), "คำถามแรก\nบรรทัดสอง");
    expect(hub.calls.at(-1)).toEqual(["chat_send", { text: "คำถามแรก\nบรรทัดสอง", chat: "made-2" }]);
    // Codex has not taken it yet: still the ✎ row, no history row (Security, #53 final round)
    expect(rowsShown().map((b) => b.querySelector(".title")!.textContent)).toEqual(["a"]);
    expect(newRow()!.querySelector(".end")!.textContent).toBe(T.list.working);
    await hub.piece({ chat: "made-2", turn: 1, item: "m1", text: "ตอบ" });
    expect(rowsShown().map((b) => b.querySelector(".title")!.textContent)).toEqual(["คำถามแรก", "a"]);
    expect(rowsShown()[0].getAttribute("aria-current")).toBe("true");
    await click(rowOf("a"));
    expect(rowOf("คำถามแรก")).not.toBeNull(); // sent: it stays
  });

  test("open a saved chat: Opening “…” after 300 ms, its turns with Markdown, NOT_SAVED for a turn with no answer, focus in the box", async () => {
    const { hub, rowOf, pane, boxOf } = await shell([row("a", 0, "เรื่อง A")]);
    await click(rowOf("เรื่อง A"));
    expect(hub.calls.at(-1)).toEqual(["chat_open", { chat: "a" }]);
    expect(pane("a")!.querySelector(".opening")).toBeNull();
    expect(boxOf("a").disabled).toBe(false); // you can type while it opens; a message waits for the history
    expect(boxOf("a").placeholder).toBe(T.placeholder.ready);
    await act(async () => vi.advanceTimersByTime(300));
    expect(pane("a")!.querySelector(".opening")!.textContent).toBe(T.openingChat("เรื่อง A"));
    const turns: HistoryTurn[] = [
      { status: "completed", items: [{ kind: "user", text: "q1" }, { kind: "answer", text: "**bold**" }] },
      { status: "interrupted", items: [{ kind: "user", text: "q2" }] },
      { status: "completed", items: [{ kind: "user", text: "q3" }, { kind: "steer", text: "s3" }, { kind: "answer", text: "a3" }] },
    ];
    await hub.resolve("chat_open", "a", { chat: "a", loaded: false, turns, lastTurn: 0 });
    const p = pane("a")!;
    expect([...p.querySelectorAll(".you")].map((y) => y.textContent!.replace(new RegExp(`^${T.you}`), ""))).toEqual(["q1", "q2", "q3", `${T.youSteered}s3`]);
    expect(p.querySelector(".codex strong")!.textContent).toBe("bold");
    expect([...p.querySelectorAll(".after")].map((x) => x.textContent)).toEqual([NOT_SAVED]);
    expect(p.textContent).toContain("s3");
    expect(document.activeElement).toBe(boxOf("a"));
    await send(boxOf("a"), "more");
    expect(hub.calls.at(-1)).toEqual(["chat_send", { text: "more", chat: "a" }]);
  });

  test("a chat that cannot be opened: Couldn’t open this chat + Try again, the box is off; a missing file drops the row", async () => {
    const { hub, rowOf, pane, boxOf } = await shell([row("a"), row("b")]);
    await click(rowOf("a"));
    await hub.reject("chat_open", "a", "timeout");
    const alert = pane("a")!.querySelector("[role=alert]")!;
    expect(alert.querySelector("h2")!.textContent).toBe(T.error.openTitle);
    expect(alert.querySelector("button")!.textContent).toBe(T.error.retry);
    expect(boxOf("a").placeholder).toBe(T.placeholder.openFailed);
    await click(alert.querySelector("button"));
    expect(hub.calls.at(-1)).toEqual(["chat_open", { chat: "a" }]);
    await hub.reject("chat_open", "a", "missing");
    expect(pane("a")!.querySelector("[role=alert] h2")!.textContent).toBe(T.error.openTitle);
    expect(pane("a")!.querySelector("[role=alert] button")).toBeNull(); // trying again would fail the same way
    expect(rowOf("a")).toBeNull();
    expect(rowOf("b")).not.toBeNull(); // the list still works
    await click(rowOf("b"));
    expect(hub.calls.at(-1)).toEqual(["chat_open", { chat: "b" }]);
  });

  test.each([
    ["missing", T.error.missing],
    ["not_ours", T.error.notOurs],
    ["bad_id", T.error.notOurs],
    ["unsafe", T.error.unsafe],
  ])("opening fails with %s: cannot open, its reason, no button; the box stays off; other kinds keep Try again", async (kind, body) => {
    const { hub, rowOf, pane, boxOf } = await shell([row("a"), row("b")]);
    await click(rowOf("a"));
    await hub.reject("chat_open", "a", kind);
    const alert = pane("a")!.querySelector("[role=alert]")!;
    expect(alert.querySelector("h2")!.textContent).toBe(T.error.openTitle);
    expect(alert.textContent).toContain(body);
    expect(alert.querySelector("button")).toBeNull();
    expect(boxOf("a").disabled).toBe(true);
    await click(rowOf("b"));
    await hub.reject("chat_open", "b", "process_died");
    expect(pane("b")!.querySelector("[role=alert]")!.textContent).toContain(T.error.openAgain);
    expect(pane("b")!.querySelector("[role=alert] button")!.textContent).toBe(T.error.retry);
  });

  test("a CLI chat cannot be opened by id: the screen only opens rows, and Rust's not_ours shows as cannot open", async () => {
    const { hub, rowOf, pane } = await shell([row("cli-id")]);
    await click(rowOf("cli-id"));
    await hub.reject("chat_open", "cli-id", "not_ours");
    expect(pane("cli-id")!.querySelector("[role=alert] h2")!.textContent).toBe(T.error.openTitle);
    expect(pane("cli-id")!.textContent).not.toContain("SECRET");
  });
});

describe("background answering and marks", () => {
  async function twoChats() {
    const t = await shell([row("a"), row("b")]);
    await click(t.rowOf("a"));
    await t.hub.resolve("chat_open", "a");
    return t;
  }

  test("A answers while B is open: A's pieces stay in A, the row shows ■ Working, then ● after done; opening A clears it", async () => {
    const { hub, rowOf, pane, boxOf, marks } = await twoChats();
    await send(boxOf("a"), "question A");
    await click(rowOf("b"));
    await hub.resolve("chat_open", "b");
    expect(rowOf("a")!.querySelector(".end")!.textContent).toBe(T.list.working); // ■ (row-mark working), the word for screen readers
    expect(rowOf("a")!.querySelector(".row-mark.working")!.getAttribute("aria-hidden")).toBe("true");
    expect(pane()!.querySelector("header .status")!.textContent).toBe(`Codex · ${T.status.ready}`); // the open chat's status
    expect(pane("a")!.hidden).toBe(true);
    await hub.piece({ chat: "a", turn: 1, item: "m1", text: "partial A" });
    expect(pane("a")!.textContent).toContain("partial A");
    expect(pane("b")!.textContent).not.toContain("partial A");
    await hub.resolve("chat_send", "a", "answer A");
    expect(marks()).toEqual(["a:●"]);
    expect(rowOf("a")!.textContent).not.toContain(T.status.working);
    expect(rowOf("a")!.querySelector(".end")!.textContent).toBe(T.list.done); // words, not only a mark (answers.md 1): for screen readers (UX/UI B)
    await click(rowOf("a"));
    expect(hub.count("chat_open")).toBe(2); // loaded: no second open
    expect(document.activeElement).toBe(boxOf("a"));
    expect(marks()).toEqual([]);
    expect(pane("a")!.querySelector(".codex")!.textContent).toContain("answer A");
  });

  test("an error in the background shows ■; Stop is the owner's own act and shows nothing", async () => {
    const { hub, rowOf, boxOf, marks } = await twoChats();
    await send(boxOf("a"), "q");
    await click(rowOf("b"));
    await hub.resolve("chat_open", "b");
    await hub.reject("chat_send", "a", "turn_failed");
    expect(marks()).toEqual(["a:■"]);
    expect(rowOf("a")!.querySelector(".end.error")!.textContent).toBe(T.list.error); // shown: it differs from the working ■ only by color
    await click(rowOf("a"));
    await send(boxOf("a"), "q2");
    await click(boxOf("a").parentElement!.querySelector("button.stop"));
    await click(rowOf("b"));
    await hub.reject("chat_send", "a", "stopped");
    expect(marks()).toEqual([]);
  });

  test("an ending drawn while its chat is open shows no mark later", async () => {
    const { hub, rowOf, boxOf, marks } = await twoChats();
    await send(boxOf("a"), "q");
    await hub.resolve("chat_send", "a", "done");
    await click(rowOf("b"));
    expect(marks()).toEqual([]);
  });

  test("Tester: A open, done arrives, switch to B before it is drawn: A shows ● (ending/seenSeq rule)", async () => {
    const { hub, rowOf, boxOf, marks } = await twoChats();
    await send(boxOf("a"), "q");
    const p = hub.pending.find((c) => c.cmd === "chat_send" && c.args.chat === "a")!;
    hub.pending.splice(hub.pending.indexOf(p), 1);
    const b = rowOf("b")!;
    await act(async () => {
      p.resolve({ turn: p.turn, text: "done", parts: ["done"] });
      await Promise.resolve(); // the handler runs; React has not drawn yet
      await Promise.resolve();
      b.click(); // the owner switches before the draw
    });
    await hub.resolve("chat_open", "b");
    expect(marks()).toEqual(["a:●"]);
  });

  test("a payload for an unknown chat, or with no chat, changes nothing", async () => {
    const { hub, boxOf, pane } = await twoChats();
    await send(boxOf("a"), "q");
    const before = pane("a")!.innerHTML;
    await hub.piece({ chat: "zzz", turn: 1, item: "m1", text: "ghost" });
    await hub.piece({ turn: 1, item: "m1", text: "ghost" });
    expect(pane("a")!.innerHTML).toBe(before);
  });

  test("process_died in a background chat: its text goes back to its own box; the dot on the list button when the list is hidden", async () => {
    const { hub, rowOf, boxOf, marks, pane, $ } = await twoChats();
    await send(boxOf("a"), "lost question");
    await click(rowOf("b"));
    await hub.resolve("chat_open", "b");
    await hub.reject("chat_send", "a", "process_died");
    expect(boxOf("a").value).toBe("lost question");
    expect(boxOf("b").value).toBe("");
    expect(marks()).toEqual(["a:■"]);
    await key(window, { key: "\\", metaKey: true });
    expect($("nav")).toBeNull();
    expect(pane()!.querySelector("header .list-toggle .dot")).not.toBeNull();
    expect(pane()!.querySelector("header .list-toggle")!.getAttribute("aria-label")).toBe(T.list.toggle + T.list.marksError); // the mark is ■ Failed (Tester, #53)
    await click($("header .list-toggle"));
    expect($("nav")).not.toBeNull();
  });
});

test("a queued send stopped before Codex got it: the queued text goes back with the S7 notice, no error mark (#53 round 2)", async () => {
  const { hub, rowOf, boxOf, pane, marks } = await shell([row("a")]);
  await click(rowOf("a"));
  await hub.resolve("chat_open", "a");
  await send(boxOf("a"), "question A");
  await type(boxOf("a"), "queued A");
  await key(boxOf("a"), { key: "Tab" });
  await hub.resolve("chat_send", "a", "answer A"); // the queue is sent
  expect(hub.calls.at(-1)).toEqual(["chat_send", { text: "queued A", chat: "a" }]);
  await key(window, { key: "Escape" });
  expect(hub.calls.at(-1)).toEqual(["chat_stop", { turn: 2, chat: "a" }]);
  await hub.reject("chat_send", "a", "not_sent");
  expect(boxOf("a").value).toBe("queued A");
  expect(pane("a")!.querySelector(".hint")!.textContent).toBe(T.notice.queue_back);
  expect(pane("a")!.querySelectorAll("[role=alert]")).toHaveLength(0);
  expect(marks()).toEqual([]);
});

describe("a queued send that fails in the background (S8 table; Tester 2)", () => {
  // every kind a queued chat_send can get: the turn's own, and those of opening Codex or the chat again on the way
  test.each(["timeout", "turn_failed", "process_died", "closed", "not_open", "not_started", "protocol", "rpc", "unsafe", "internal", "text_too_long", "missing", "not_ours", "unsafe_folder", "not_installed", "not_signed_in", "wrong_version"])(
    "%s: the queued text goes back into that chat's box with the S7 notice, the row shows ■ Failed, no other chat changes",
    async (kind) => {
      const { hub, rowOf, boxOf, pane, marks } = await shell([row("a"), row("b")]);
      await click(rowOf("a"));
      await hub.resolve("chat_open", "a");
      await send(boxOf("a"), "question A");
      await type(boxOf("a"), "queued A");
      await key(boxOf("a"), { key: "Tab" });
      await type(boxOf("a"), "draft A");
      await click(rowOf("b"));
      await hub.resolve("chat_open", "b");
      await hub.resolve("chat_send", "a", "answer A"); // the queue is sent in the background
      expect(hub.calls.at(-1)).toEqual(["chat_send", { text: "queued A", chat: "a" }]);
      expect(rowOf("a")!.textContent).toContain(T.status.working);
      await hub.reject("chat_send", "a", kind);
      expect(marks()).toEqual(["a:■"]);
      expect(rowOf("a")!.querySelector(".end")!.textContent).toBe(T.list.error);
      expect(boxOf("b").value).toBe("");
      await click(rowOf("a"));
      expect(boxOf("a").value).toBe("queued A\n\ndraft A");
      expect(pane("a")!.querySelector(".hint")!.textContent).toBe(T.notice.queue_back);
      expect(pane("a")!.querySelector(".queued")).toBeNull();
      const alerts = pane("a")!.querySelectorAll("[role=alert]");
      expect(alerts).toHaveLength(1);
      expect(alerts[0].querySelector("button")).toBeNull(); // the text is in the box: no second way to send it
      expect(hub.count("chat_send")).toBe(2); // nothing sent by itself
    },
  );
});

describe("the list button and unloading (Tester, #53)", () => {
  test("the list button says which marks wait: Done, Failed, or both", async () => {
    const { hub, rowOf, boxOf, pane, $ } = await shell([row("a"), row("b"), row("c")]);
    for (const c of ["a", "b"]) {
      await click(rowOf(c));
      await hub.resolve("chat_open", c);
      await send(boxOf(c), `q ${c}`);
    }
    await click(rowOf("c"));
    await hub.resolve("chat_open", "c");
    await key(window, { key: "\\", metaKey: true });
    const label = () => pane()!.querySelector("header .list-toggle")!.getAttribute("aria-label");
    expect(label()).toBe(T.list.toggle);
    await hub.resolve("chat_send", "a", "answer");
    expect(label()).toBe(T.list.toggle + T.list.marksDone);
    await hub.reject("chat_send", "b", "turn_failed");
    expect(label()).toBe(T.list.toggle + T.list.marksBoth);
    expect($("nav")).toBeNull();
  });

  test("a hidden chat is let go in Codex once it is idle; the screen keeps its turns and draft, and its next send works", async () => {
    const { hub, rowOf, boxOf, pane } = await shell([row("a"), row("b"), row("c")]);
    const released = (c: string) => hub.calls.filter(([cmd, x]) => cmd === "chat_release" && x?.chat === c).length;
    await click(rowOf("a"));
    await hub.resolve("chat_open", "a");
    await type(boxOf("a"), "draft A");
    await click(rowOf("b"));
    await hub.resolve("chat_open", "b");
    expect(released("a")).toBe(1); // hidden and idle: Codex lets it go
    expect(pane("a")).not.toBeNull(); // the screen keeps it (the cap is separate)
    expect(released("b")).toBe(0); // open: kept
    // a chat that answers is let go only after it ends
    await send(boxOf("b"), "q b");
    await click(rowOf("c"));
    await hub.resolve("chat_open", "c");
    expect(released("b")).toBe(0);
    await hub.resolve("chat_send", "b", "answer b");
    expect(released("b")).toBe(1);
    // back to a: nothing is opened again on screen; its next send goes out (Rust opens it in Codex again)
    await click(rowOf("a"));
    expect(hub.count("chat_open")).toBe(3);
    expect(boxOf("a").value).toBe("draft A");
    await key(boxOf("a"), { key: "Enter" });
    expect(hub.calls.at(-1)).toEqual(["chat_send", { text: "draft A", chat: "a" }]);
    expect(released("a")).toBe(1); // once per time it went idle while hidden
    await click(rowOf("c"));
    expect(released("a")).toBe(1); // answering: not yet
  });
});

describe("S11 suggestion cards and letting a chat go (Tester #94, 5)", () => {
  test("a hidden chat let go in Codex loses its suggestion card (Rust dropped it): back in it, the card does not come back", async () => {
    const { hub, rowOf, boxOf, pane } = await shell([row("a"), row("b")]);
    const cardIn = (c: string) => pane(c)!.querySelector('[data-testid="suggest-card"]');
    await click(rowOf("a"));
    await hub.resolve("chat_open", "a");
    await send(boxOf("a"), "q a");
    await hub.emit("chat://suggestion", { chat: "a", turn: hub.turnOf("a")!, suggestionId: "s1", text: "Use tabs." });
    await hub.resolve("chat_send", "a", "answer a");
    expect(cardIn("a")).not.toBeNull();
    await click(rowOf("b"));
    await hub.resolve("chat_open", "b");
    expect(hub.calls.filter(([c, x]) => c === "chat_release" && x?.chat === "a")).toHaveLength(1);
    await click(rowOf("a"));
    expect(cardIn("a")).toBeNull();
    expect([...pane("a")!.querySelectorAll(".codex p.after")].map((p) => p.textContent)).toEqual([T.memo.gone]);
    expect(hub.count("memory_suggestion_dismiss")).toBe(0); // Rust already dropped it
  });
});

describe("a new chat made after it was left (Tester, #53)", () => {
  test("chat_new answers after the owner opened another chat: Codex lets that new chat go at once", async () => {
    const hub = fakeHub();
    const host = await mountShell(hub);
    await hub.resolve("chat_list", undefined, { chats: [row("b")], next: null });
    await click(dom(host).rowOf("b")); // left before Codex made it
    await hub.resolve("chat_open", "b");
    expect(hub.count("chat_release")).toBe(0);
    await hub.resolve("chat_new");
    expect(hub.calls.filter(([c]) => c === "chat_release")).toEqual([["chat_release", { chat: "made-1" }]]);
    expect(dom(host).pane("b")).not.toBeNull();
    expect(dom(host).rowsShown().map((r) => r.querySelector(".title")!.textContent)).toEqual(["b"]);
  });
});

/** `chat_new` answers and the owner clicks `target` in one React batch: the answer first (`answerFirst`), or the click */

describe("a new chat made in the same React batch as the switch (Tester, #53 round 2)", () => {
  for (const answerFirst of [true, false]) {
    test(`chat_new answers ${answerFirst ? "just before" : "just after"} the click on another chat: Codex lets it go once`, async () => {
      const hub = fakeHub();
      const host = await mountShell(hub);
      await hub.resolve("chat_list", undefined, { chats: [row("b")], next: null });
      await sameBatch(hub, dom(host).rowOf("b")!, answerFirst);
      await hub.resolve("chat_open", "b");
      expect(hub.calls.filter(([c]) => c === "chat_release")).toEqual([["chat_release", { chat: "made-1" }]]);
      expect(dom(host).pane("made-1")).toBeNull();
      expect(dom(host).pane("b")).not.toBeNull();
    });
  }
});

describe("stopping until Codex confirms (Security, #53; copy UX/UI)", () => {
  test("after Stop: Stopping in the header, the row and the hint; Enter and Tab do nothing; after 5 s it says how long", async () => {
    const { hub, rowOf, boxOf, pane } = await shell([row("a"), row("b")]);
    await click(rowOf("a"));
    await hub.resolve("chat_open", "a");
    await send(boxOf("a"), "question A");
    await key(window, { key: "Escape" });
    expect(hub.count("chat_stop")).toBe(1);
    const a = pane("a")!;
    expect(a.querySelector("header .status")!.textContent).toBe(`Codex · ${T.status.stopping}`);
    expect(a.querySelector(".hint")!.textContent).toBe(T.hint.stopping);
    expect(a.querySelector(".hint")!.classList.contains("sr")).toBe(false);
    expect(boxOf("a").placeholder).toBe(T.placeholder.stopping);
    const stopBtn = a.querySelector<HTMLButtonElement>("button.stop")!;
    expect([stopBtn.disabled, stopBtn.getAttribute("aria-label")]).toEqual([true, T.stopping]);
    expect(a.querySelector(".spin")).toBeNull(); // no spinner in the box (S13); the ring comes with Codex's numbers
    // typed text waits in the box: Enter does not steer, Tab does not queue (and keeps focus)
    await type(boxOf("a"), "next one");
    const steerBtn = a.querySelector<HTMLButtonElement>("button.steer-btn")!;
    expect([steerBtn.disabled, steerBtn.getAttribute("aria-label")]).toEqual([true, T.stopping]);
    const enter = await key(boxOf("a"), { key: "Enter" });
    const tab = await key(boxOf("a"), { key: "Tab" });
    expect([enter.defaultPrevented, tab.defaultPrevented]).toEqual([true, true]);
    expect(hub.count("chat_steer")).toBe(0);
    expect(a.querySelector(".queued")).toBeNull();
    expect(a.querySelector(".hint")!.textContent).toBe(T.hint.stopping);
    expect(boxOf("a").value).toBe("next one");
    await key(window, { key: "Escape" });
    expect(hub.count("chat_stop")).toBe(1); // once
    await act(async () => vi.advanceTimersByTime(5000));
    expect(a.querySelector(".hint")!.textContent).toBe(T.hint.stoppingLong(5000));
    await act(async () => vi.advanceTimersByTime(60_000));
    expect(a.querySelector(".hint")!.textContent).toBe(T.hint.stoppingLong(65000));
    // the other chat works meanwhile; the list shows ■ Stopping for a
    await click(rowOf("b"));
    await hub.resolve("chat_open", "b");
    expect(rowOf("a")!.querySelector(".end")!.textContent).toBe(T.list.stopping); // ■ (row-mark working), the word for screen readers
    expect(rowOf("a")!.querySelector(".row-mark.working")!.getAttribute("aria-hidden")).toBe("true");
    await send(boxOf("b"), "in B");
    expect(hub.calls.at(-1)).toEqual(["chat_send", { text: "in B", chat: "b" }]);
    // Codex confirms: a is stopped, its text is still in the box and can be sent
    await hub.reject("chat_send", "a", "stopped");
    expect(rowOf("a")!.textContent).not.toContain(T.stopping);
    await click(rowOf("a"));
    expect(pane("a")!.querySelector("header .status")!.textContent).toBe(`Codex · ${T.status.ready}`);
    expect(boxOf("a").value).toBe("next one");
    await key(boxOf("a"), { key: "Enter" });
    expect(hub.calls.at(-1)).toEqual(["chat_send", { text: "next one", chat: "a" }]);
  });

  test("a queued message waits while stopping: its steer button is off and says so (Tester, #53)", async () => {
    const { hub, rowOf, boxOf, pane } = await shell([row("a")]);
    await click(rowOf("a"));
    await hub.resolve("chat_open", "a");
    await send(boxOf("a"), "question A");
    await type(boxOf("a"), "queued A");
    await key(boxOf("a"), { key: "Tab" });
    const q = () => pane("a")!.querySelector<HTMLButtonElement>(".queued .q-act")!;
    expect(q().disabled).toBe(false);
    await key(window, { key: "Escape" });
    expect([q().disabled, q().getAttribute("aria-label")]).toEqual([true, T.stopping]);
    await click(q());
    expect(hub.count("chat_steer")).toBe(0);
    expect(pane("a")!.querySelector(".queued")).not.toBeNull();
  });

  test("Codex never confirms: Rust stops it after its wait and the chat ends as Codex died, its text back in the box", async () => {
    const { hub, rowOf, boxOf, pane } = await shell([row("a")]);
    await click(rowOf("a"));
    await hub.resolve("chat_open", "a");
    await send(boxOf("a"), "question A");
    await key(window, { key: "Escape" });
    await hub.reject("chat_send", "a", "process_died");
    expect(pane("a")!.querySelector("header .status")!.textContent).toBe(`Codex · ${T.status.ready}`);
    expect(pane("a")!.querySelector("[role=alert] h2")!.textContent).toBe(T.error.process_died.title);
    expect(boxOf("a").value).toBe("question A");
  });
});

describe("keys and the drawer", () => {
  // hiding the list from inside it: focus goes to the list button, never to the page (UX/UI, #56)
  for (const [how, narrowCase] of [["◫", false], ["⌘\\", false], ["◫", true], ["⌘\\", true], ["Esc", true]] as const) {
    test(`hiding the list with ${how} while focus is in it (${narrowCase ? "drawer" : "list shown"}): focus goes to the list button`, async () => {
      setNarrow(narrowCase);
      const { $, pane } = await shell([row("a")]);
      if (narrowCase) await click($("header .list-toggle"));
      const row0 = $("nav .bot-row")!;
      row0.focus();
      expect(document.activeElement).toBe(row0);
      if (how === "◫") await click($("nav .list-hide"));
      else await key(row0, how === "Esc" ? { key: "Escape" } : { key: "\\", metaKey: true });
      expect($("nav")).toBeNull();
      expect(document.activeElement).toBe(pane()!.querySelector("header .list-toggle"));
    });
  }

  /** A mouse click as WebKit does it: mousedown first, which moves focus to the page unless the button prevents it */
  async function mouseClick(el: HTMLElement) {
    await act(async () => {
      const down = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
      el.dispatchEvent(down);
      if (!down.defaultPrevented) (document.activeElement as HTMLElement | null)?.blur();
    });
    await click(el);
  }

  // a mouse click on ◫ or +: the press never takes focus (Tester, #57)
  for (const narrowCase of [false, true]) {
    const where = narrowCase ? "drawer at 420" : "list at 1200";
    test(`a mouse click on ◫ from a row (${where}): focus ends on the list button`, async () => {
      setNarrow(narrowCase);
      const { $, pane } = await shell([row("a")]);
      if (narrowCase) await click($("header .list-toggle"));
      $("nav .bot-row")!.focus();
      await mouseClick($("nav .list-hide")!);
      expect($("nav")).toBeNull();
      expect(document.activeElement).toBe(pane()!.querySelector("header .list-toggle"));
    });

    // at 420 the box cannot be typed in while the drawer is open (the chat behind it is inert), so only 1200 applies
    if (!narrowCase) test(`a mouse click on ◫ while typing in the box (${where}): focus stays in the box`, async () => {
      setNarrow(narrowCase);
      const { $, boxOf } = await shell([row("a")]);
      boxOf().focus();
      await mouseClick($("nav .list-hide")!);
      expect($("nav")).toBeNull();
      expect(document.activeElement).toBe(boxOf());
    });
  }

  test("no + button on either top row (owner, S9 round 4): ✎ New chat in the bottom bar and ⌘N make a new chat", async () => {
    const { $, pane } = await shell([row("a")]);
    expect($(".new-chat")).toBeNull();
    await key(window, { key: "\\", metaKey: true });
    expect(pane()!.querySelector("header .new-chat")).toBeNull();
  });

  test("⌘\\ while focus is in the box hides the list and leaves focus in the box", async () => {
    const { $, boxOf } = await shell([row("a")]);
    boxOf().focus();
    await key(boxOf(), { key: "\\", metaKey: true });
    expect($("nav")).toBeNull();
    expect(document.activeElement).toBe(boxOf());
  });

  test("⌘N opens a new chat (once: a new chat stays the one), ⌘\\ hides and shows the list", async () => {
    const { hub, rowOf, newRow, $ } = await shell([row("a")]);
    await click(rowOf("a"));
    await hub.resolve("chat_open", "a");
    await key(window, { key: "n", metaKey: true });
    expect(hub.count("chat_new")).toBe(2);
    await hub.resolve("chat_new");
    expect(newRow()!.getAttribute("aria-current")).toBe("true");
    await key(window, { key: "n", metaKey: true });
    expect(hub.count("chat_new")).toBe(2);
    await key(window, { key: "\\", metaKey: true });
    expect($("nav")).toBeNull();
    expect($("section.pane:not([hidden]) header .bot-chats-btn .nm")!.textContent).toBe(T.list.newChat);
    await key(window, { key: "\\", metaKey: true });
    expect($("nav")).not.toBeNull();
  });

  test("drawer (≤ 560 px): hidden at first; Esc closes the drawer only, never also stops; picking a chat closes it", async () => {
    setNarrow(true);
    const { hub, $, boxOf, rowOf } = await shell([row("a")]);
    expect($("nav")).toBeNull();
    await send(boxOf(), "q");
    await click($("header .list-toggle"));
    expect($("nav.drawer")).not.toBeNull();
    expect($(".scrim")).not.toBeNull();
    expect(document.activeElement?.closest("nav")).not.toBeNull(); // focus in the drawer
    await key(boxOf(), { key: "Escape" });
    expect($("nav")).toBeNull();
    expect(hub.count("chat_stop")).toBe(0);
    await key(boxOf(), { key: "Escape" });
    expect(hub.count("chat_stop")).toBe(1); // no drawer: Esc stops (S5)
    await click($("header .list-toggle"));
    await click($(".scrim"));
    expect($("nav")).toBeNull();
    await click($("header .list-toggle"));
    await click(rowOf("a"));
    expect($("nav")).toBeNull();
  });

  test("Esc in a hidden chat never stops it", async () => {
    const { hub, rowOf, boxOf } = await shell([row("a"), row("b")]);
    await click(rowOf("a"));
    await hub.resolve("chat_open", "a");
    await send(boxOf("a"), "q");
    await click(rowOf("b"));
    await hub.resolve("chat_open", "b");
    await key(boxOf("b"), { key: "Escape" });
    expect(hub.count("chat_stop")).toBe(0);
  });
});

describe("the cap", () => {
  test(`at most ${MAX_PANES} chats keep turns: the least recently opened idle one goes (chat_release), keeps its draft, reopens from Codex`, async () => {
    const chats = ["c1", "c2", "c3", "c4", "c5", "c6"];
    const { hub, rowOf, boxOf, host } = await shell(chats.map((c) => row(c)));
    for (const c of chats.slice(0, 5)) {
      await click(rowOf(c));
      await hub.resolve("chat_open", c);
    }
    await type(boxOf("c1"), "draft of c1");
    await send(boxOf("c5"), "c5 runs"); // answering: never dropped
    await click(rowOf("c2")); // c2 used again: c1 is now the oldest
    await click(rowOf("c6"));
    expect(host.querySelectorAll("section.pane")).toHaveLength(MAX_PANES);
    expect(hub.calls.filter(([c, a]) => c === "chat_release" && a?.chat === "c1")).toHaveLength(1); // let go once: hidden and idle
    expect(dom(host).pane("c1")).toBeNull();
    await hub.resolve("chat_open", "c6");
    await click(rowOf("c1"));
    expect(hub.calls.at(-1)).toEqual(["chat_open", { chat: "c1" }]);
    await hub.resolve("chat_open", "c1", { chat: "c1", loaded: false, turns: [{ status: "completed", items: [{ kind: "user", text: "old" }, { kind: "answer", text: "old answer" }] }], lastTurn: 0 });
    expect(boxOf("c1").value).toBe("draft of c1");
    expect(dom(host).pane("c1")!.textContent).toContain("old answer");
    expect(dom(host).pane("c5")).not.toBeNull();
  });
});

describe("the cap keeps text in flight (Tester, ed7490d)", () => {
  test("a chat with a steer waiting for its result is never dropped; once it settles, the steer, the queue and the draft come back in that order", async () => {
    const chats = ["a", "b", "c", "d", "e", "f", "g"];
    const { hub, rowOf, boxOf, pane, host } = await shell(chats.map((c) => row(c)));
    await click(rowOf("a"));
    await hub.resolve("chat_open", "a");
    await send(boxOf("a"), "question A");
    await type(boxOf("a"), "queued A");
    await key(boxOf("a"), { key: "Tab" });
    await send(boxOf("a"), "pending steer A");
    await type(boxOf("a"), "draft A");
    await click(pane("a")!.querySelector("button.stop"));
    await hub.reject("chat_send", "a", "stopped"); // the steer's result has not come yet
    for (const c of ["b", "c", "d", "e", "f"]) {
      await click(rowOf(c));
      await hub.resolve("chat_open", c);
    }
    expect(pane("a")).not.toBeNull(); // still waiting for its steer: kept
    expect(host.querySelectorAll("section.pane")).toHaveLength(MAX_PANES);
    expect(hub.calls.some(([c, x]) => c === "chat_release" && x?.chat === "a")).toBe(false);
    await hub.reject("chat_steer", "a", "stopping");
    await click(rowOf("g")); // now a is the oldest quiet chat
    await hub.resolve("chat_open", "g");
    expect(pane("a")).toBeNull();
    expect(hub.calls.filter(([c, x]) => c === "chat_release" && x?.chat === "a")).toHaveLength(1);
    await click(rowOf("a"));
    await hub.resolve("chat_open", "a");
    expect(boxOf("a").value).toBe("pending steer A\n\nqueued A\n\ndraft A");
  });

  test("six chats answering, then one ends while another is open: the cap drops it at once", async () => {
    const chats = ["a", "b", "c", "d", "e", "f"];
    const { hub, rowOf, boxOf, pane, host } = await shell(chats.map((c) => row(c)));
    for (const c of chats) {
      await click(rowOf(c));
      await hub.resolve("chat_open", c);
      await send(boxOf(c), `question ${c}`);
    }
    expect(host.querySelectorAll("section.pane")).toHaveLength(6); // all answering: none may go
    await hub.resolve("chat_send", "a", "answer a");
    expect(host.querySelectorAll("section.pane")).toHaveLength(MAX_PANES);
    expect(pane("a")).toBeNull();
    expect(hub.calls.filter(([c, x]) => c === "chat_release" && x?.chat === "a")).toHaveLength(1);
    expect(pane("f")).not.toBeNull();
  });

  test("a chat whose last turn failed is not dropped (its error stays on screen)", async () => {
    const chats = ["a", "b", "c", "d", "e", "f"];
    const { hub, rowOf, boxOf, pane } = await shell(chats.map((c) => row(c)));
    await click(rowOf("a"));
    await hub.resolve("chat_open", "a");
    await send(boxOf("a"), "q");
    await hub.reject("chat_send", "a", "turn_failed");
    for (const c of chats.slice(1)) {
      await click(rowOf(c));
      await hub.resolve("chat_open", c);
    }
    expect(pane("a")!.querySelector("[role=alert]")).not.toBeNull();
    expect(pane("b")).toBeNull(); // the oldest quiet one went instead
  });
});

describe("scopedApi", () => {
  test("adds the chat to every command, opens or makes the chat on chat_start, drops other chats' pieces", async () => {
    const seen: [string, unknown][] = [];
    let h: ((e: { payload: unknown }) => void) | null = null;
    const api: Api = {
      invoke: async <T,>(cmd: string, args?: Record<string, unknown>) => (seen.push([cmd, args]), (cmd === "chat_new" ? { chat: "n1" } : null) as T),
      listen: async (_e, handler) => ((h = handler as typeof h), () => {}),
    };
    const made: string[] = [];
    const pane = { chat: null as string | null };
    const s = scopedApi(api, pane, (c) => made.push(c));
    const got: unknown[] = [];
    await s.listen(PIECE, (e) => got.push(e.payload));
    h!({ payload: { chat: "n1", text: "early" } }); // before the chat exists: no chat is this one
    await s.invoke("chat_start");
    await s.invoke("chat_send", { text: "x" });
    await s.invoke("chat_close");
    await s.invoke("chat_start");
    expect(seen).toEqual([["chat_new", { last: true }], ["chat_send", { text: "x", chat: "n1" }], ["chat_open", { chat: "n1" }]]);
    await s.invoke("chat_start", { retrySignIn: true });
    expect(seen.at(-1)).toEqual(["chat_open", { chat: "n1", retrySignIn: true }]);
    const unopened = scopedApi(api, { chat: null }, () => {});
    await unopened.invoke("chat_start", { retrySignIn: true });
    expect(seen.at(-1)).toEqual(["chat_new", { last: true, retrySignIn: true }]);
    expect(made).toEqual(["n1"]);
    h!({ payload: { chat: "n1", text: "mine" } });
    h!({ payload: { chat: "n2", text: "other" } });
    h!({ payload: null });
    expect(got).toEqual([{ chat: "n1", text: "mine" }]);
  });

  test("chat_new_claude with `swap`: one chat_new with `replace` (Rust makes the new Claude chat and lets the empty one go); without it, a plain new chat; a failure changes nothing", async () => {
    const seen: [string, unknown][] = [];
    let fail = false;
    const api: Api = {
      invoke: async <T,>(cmd: string, args?: Record<string, unknown>) => {
        seen.push([cmd, args]);
        if (fail) throw { kind: "claude_start_failed" };
        return { chat: "claude-2" } as T;
      },
      listen: async () => () => {},
    };
    const made: [string, string | null | undefined, boolean | undefined][] = [];
    const pane = { chat: "claude-1" as string | null, folder: undefined as string | null | undefined };
    const s = scopedApi(api, pane, (c, old, claude) => made.push([c, old, claude]));
    fail = true;
    await expect(s.invoke("chat_new_claude", { model: "claude-sonnet-5-5", swap: true })).rejects.toEqual({ kind: "claude_start_failed" });
    expect(pane).toEqual({ chat: "claude-1", folder: undefined });
    expect(made).toEqual([]);
    fail = false;
    await s.invoke("chat_new_claude", { model: "claude-sonnet-5-5", swap: true });
    expect(seen.at(-1)).toEqual(["chat_new", { engine: "claude", model: "claude-sonnet-5-5", replace: "claude-1" }]);
    expect(pane).toEqual({ chat: "claude-2", folder: null });
    expect(made).toEqual([["claude-2", "claude-1", true]]);
    // a new chat (not an empty Claude one) sends no `replace`
    await s.invoke("chat_new_claude", { model: "claude-haiku-5-5" });
    expect(seen.at(-1)).toEqual(["chat_new", { engine: "claude", model: "claude-haiku-5-5" }]);
  });

  test("S16 chat_new_codex: one chat_new with `replace` (Rust makes the Codex chat and lets the empty Claude one go); the pane is text only; a failure changes nothing", async () => {
    const seen: [string, unknown][] = [];
    let fail = false;
    const api: Api = {
      invoke: async <T,>(cmd: string, args?: Record<string, unknown>) => {
        seen.push([cmd, args]);
        if (fail) throw { kind: "codex_unavailable" };
        return { chat: "codex-2" } as T;
      },
      listen: async () => () => {},
    };
    const made: [string, string | null | undefined, boolean | undefined][] = [];
    const pane = { chat: "claude-1" as string | null, folder: undefined as string | null | undefined };
    const s = scopedApi(api, pane, (c, old, claude) => made.push([c, old, claude]));
    fail = true;
    await expect(s.invoke("chat_new_codex")).rejects.toEqual({ kind: "codex_unavailable" });
    expect(pane).toEqual({ chat: "claude-1", folder: undefined });
    expect(made).toEqual([]);
    fail = false;
    await s.invoke("chat_new_codex");
    expect(seen.at(-1)).toEqual(["chat_new", { replace: "claude-1" }]);
    expect(pane).toEqual({ chat: "codex-2", folder: null });
    expect(made).toEqual([["codex-2", "claude-1", false]]);
  });
});


describe("S9 search", () => {
  test("typing filters the loaded rows at once (trimmed, any case); the first letter loads the rest once; a later page adds only matches; clearing brings the list back without asking again", async () => {
    const all = many(120, (i) => (i === 3 ? "Apple pie" : i === 113 ? "apple crumble" : `Chat ${i}`));
    const { hub, host } = await pagedShell(all);
    await typeIn(await field(host), "  APPLE ");
    expect(savedShown(host)).toEqual(["Apple pie"]); // at once, from page 1
    expect(pending(hub)).toEqual(["p1"]);
    expect(statusOf(host)).toBe(""); // not before every page
    await hub.resolve("chat_list", undefined, pageOf(all, 1));
    expect(pending(hub)).toEqual(["p2"]);
    await hub.resolve("chat_list", undefined, pageOf(all, 2));
    expect(savedShown(host)).toEqual(["Apple pie", "apple crumble"]);
    expect(statusOf(host)).toBe(T.search.found(2));
    expect(hub.count("chat_list")).toBe(3);
    await click(host.querySelector(".bot-search button"));
    expect(savedShown(host)).toHaveLength(120); // all loaded pages stay
    expect(moreOf(host)).toBeNull(); // nothing left to load
    await typeIn(await field(host), "chat 11");
    expect(savedShown(host)).toEqual(["Chat 11", ...Array.from({ length: 10 }, (_, i) => `Chat ${110 + i}`).filter((t) => t !== "Chat 113")]); // 113 is the crumble
    expect(hub.count("chat_list")).toBe(3); // once per session: never asked again
  });

  test("a chat on page 3 of 120 is found; Searching older chats while nothing matched, never No chats match before the last page; empty headings hidden", async () => {
    const all = many(120, (i) => (i === 117 ? "หาฉันให้เจอ" : `Chat ${i}`));
    const { hub, host } = await pagedShell(all);
    await typeIn(await field(host), "หาฉัน");
    expect(notes(host)).toEqual([T.search.loading]);
    expect(host.querySelectorAll("nav section")).toHaveLength(0); // no heading without rows
    await hub.resolve("chat_list", undefined, pageOf(all, 1));
    expect(notes(host)).toEqual([T.search.loading]);
    expect(host.textContent).not.toContain(NO_MATCH);
    await hub.resolve("chat_list", undefined, pageOf(all, 2));
    expect(savedShown(host)).toEqual(["หาฉันให้เจอ"]);
    expect(notes(host)).toEqual([]);
    expect([...host.querySelectorAll("nav section h3")].map((h) => h.textContent)).toEqual([T.list.group.earlier]);
    expect(statusOf(host)).toBe(T.search.found(1));
  });

  test("no match once every page is loaded: the line with the text as typed; the field keeps its text", async () => {
    const { host, rowsShown } = await shell([row("a"), row("b", 1)]);
    await typeIn(await field(host), " zz ");
    expect(notes(host)).toEqual([T.search.noMatch("zz")]);
    expect(statusOf(host)).toBe(T.search.noMatch("zz"));
    expect(rowsShown()).toEqual([]);
    expect(host.querySelectorAll("nav section")).toHaveLength(0);
    expect(fieldOf(host)!.value).toBe(" zz ");
    expect(host.textContent).not.toContain(EMPTY_LIST);
  });

  test("loading the rest fails: what matched stays, the fail line under it, Try again asks the same page again", async () => {
    const all = many(80, (i) => (i === 70 ? "Chat later" : `Chat ${i}`));
    const { hub, host } = await pagedShell(all);
    await typeIn(await field(host), "chat 1");
    await hub.reject("chat_list", undefined, "timeout");
    const alert = host.querySelector("nav [role=alert]")!;
    expect(alert.textContent).toBe(T.search.failed + T.error.retry);
    expect(alert.compareDocumentPosition(host.querySelector("nav section:last-of-type")!) & Node.DOCUMENT_POSITION_PRECEDING).toBeTruthy(); // under the rows
    expect(savedShown(host)).toEqual(["Chat 1", ...Array.from({ length: 10 }, (_, i) => `Chat ${10 + i}`)]);
    expect(host.textContent).not.toContain(T.list.failed); // the list's own error is not used
    expect(statusOf(host)).toBe("");
    expect(pending(hub)).toEqual([]); // no retry by itself
    await click(alert.querySelector("button.act"));
    expect(pending(hub)).toEqual(["p1"]);
    await typeIn(await field(host), "chat later");
    await hub.resolve("chat_list", undefined, pageOf(all, 1));
    expect(savedShown(host)).toEqual(["Chat later"]);
    expect(host.querySelector("nav [role=alert]")).toBeNull();
  });

  test("clearing after a failure starts a new session: the next letter tries again", async () => {
    const all = many(60);
    const { hub, host } = await pagedShell(all);
    await typeIn(await field(host), "x");
    await hub.reject("chat_list", undefined, "process_died");
    await key(await field(host), { key: "Escape" });
    expect(fieldOf(host)!.value).toBe("");
    expect(host.querySelector("nav [role=alert]")).toBeNull();
    expect(moreOf(host)).not.toBeNull(); // the panel's paging is there
    await typeIn(await field(host), "y");
    expect(pending(hub)).toEqual(["p1"]);
  });

  test("a page of a search already cleared fails late: no fail line, and the next search asks again", async () => {
    const { hub, host } = await pagedShell(many(60));
    await typeIn(await field(host), "x");
    await typeIn(await field(host), "");
    await hub.reject("chat_list", undefined, "timeout");
    await typeIn(await field(host), "y");
    expect(host.querySelector("nav [role=alert]")).toBeNull();
    expect(pending(hub)).toEqual(["p1"]);
  });

  test("Show older chats then typing at once: one page on its way at a time, no row twice", async () => {
    const all = many(120);
    const { hub, host } = await pagedShell(all);
    await click(moreOf(host));
    await typeIn(await field(host), "chat");
    expect(pending(hub)).toEqual(["p1"]);
    await hub.resolve("chat_list", undefined, pageOf(all, 1));
    await hub.resolve("chat_list", undefined, pageOf(all, 2));
    expect(savedShown(host)).toHaveLength(120);
    expect(new Set(savedShown(host)).size).toBe(120);
  });

  test("the top row: the search field and + for a new bot; no New chat or 🔍 in the bottom bar", async () => {
    const { host } = await shell([row("a")]);
    expect(fieldOf(host)).not.toBeNull();
    expect(host.querySelector(`nav .bots-top [aria-label="${B.newBot}"]`)).not.toBeNull();
    expect(host.querySelector("nav .chats-bottom .find, nav .chats-bottom .new-row")).toBeNull();
  });

  test("⌘F shows a hidden list and opens the field with focus in it; ⌘F in the field selects its text", async () => {
    const { host, $ } = await shell([row("a")]);
    await key(window, { key: "\\", metaKey: true });
    expect($("nav")).toBeNull();
    const e = await key(window, { key: "f", metaKey: true });
    expect(e.defaultPrevented).toBe(true);
    expect(document.activeElement).toBe(fieldOf(host));
    await typeIn(await field(host), "abc");
    fieldOf(host)!.setSelectionRange(3, 3);
    await key(await field(host), { key: "f", metaKey: true });
    expect([fieldOf(host)!.selectionStart, fieldOf(host)!.selectionEnd]).toEqual([0, 3]);
  });

  test("at ≤ 560 px ⌘F opens the drawer with focus in the field; Esc on the empty field closes the field and the drawer, focus goes to the box", async () => {
    setNarrow(true);
    const { host, $, boxOf } = await shell([row("a")]);
    await key(boxOf(), { key: "f", metaKey: true });
    expect($("nav.drawer")).not.toBeNull();
    expect(document.activeElement).toBe(fieldOf(host));
    await typeIn(await field(host), "a");
    await key(await field(host), { key: "Escape" });
    expect($("nav.drawer")).not.toBeNull(); // the first Esc only clears
    expect(fieldOf(host)!.value).toBe("");
    await key(fieldOf(host)!, { key: "Escape" });
    expect($("nav")).toBeNull();
    expect(document.activeElement).toBe(boxOf());
  });

  test("Esc in the field never stops a turn, also while the open chat is answering; at 1200 px the empty field's Esc goes to the box and the list stays", async () => {
    const { hub, host, $, boxOf } = await shell([row("a")]);
    await send(boxOf(), "question");
    expect(boxOf().closest("section")!.querySelector(".status")!.getAttribute("data-phase")).toBe("working");
    await typeIn(await field(host), "q");
    await key(fieldOf(host)!, { key: "Escape" });
    await key(fieldOf(host)!, { key: "Escape" });
    expect(hub.count("chat_stop")).toBe(0);
    expect($("nav")).not.toBeNull();
    expect(fieldOf(host)!.value).toBe("");
    expect(document.activeElement).toBe(boxOf());
    await key(boxOf(), { key: "Escape" }); // out of the field, Esc still stops (S4)
    expect(hub.count("chat_stop")).toBe(1);
  });

  test("× clears the text: every row shown, focus stays in the field; a mouse press on it keeps focus", async () => {
    const { host } = await shell([row("a"), row("b")]);
    await typeIn(await field(host), "a");
    expect(savedShown(host)).toEqual(["a"]);
    const x = host.querySelector<HTMLButtonElement>(".bot-search button")!;
    expect(x.getAttribute("aria-label")).toBe(B.clear);
    const down = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
    x.dispatchEvent(down);
    expect(down.defaultPrevented).toBe(true); // WebKit would move focus to the page (#57)
    await click(x);
    expect(fieldOf(host)!.value).toBe("");
    expect(document.activeElement).toBe(fieldOf(host));
    expect(savedShown(host)).toEqual(["a", "b"]);
  });

  test("Enter opens the first match; ↓ moves focus to it; with no match Enter does nothing", async () => {
    const { hub, host, pane } = await shell([row("a", 0, "alpha"), row("b", 0, "beta"), row("c", 0, "gamma")]);
    await typeIn(await field(host), "ta");
    await key(await field(host), { key: "ArrowDown" });
    expect(document.activeElement?.querySelector(".title")?.textContent).toBe("beta");
    await typeIn(await field(host), "zz");
    await key(await field(host), { key: "Enter" });
    expect(hub.count("chat_open")).toBe(0);
    await typeIn(await field(host), "MMA");
    await key(await field(host), { key: "Enter" });
    expect(hub.calls.filter(([c]) => c === "chat_open")).toEqual([["chat_open", { chat: "c" }]]);
    expect(pane()!.getAttribute("data-chat")).toBe("c");
    expect(host.querySelector("nav button.row[aria-current=true] .title")!.textContent).toBe("gamma"); // the open row, still matching
  });

  test("a chat that gets its row while a search is open shows only if it matches; marks stay", async () => {
    const { hub, host, boxOf, rowOf, marks } = await shell([row("b", 0, "beta")]);
    await typeIn(await field(host), "beta");
    expect(dom(host).rowsShown().map((x) => x.querySelector(".title")!.textContent)).toEqual(["beta"]);
    await send(boxOf(), "hello world");
    await click(rowOf("beta"));
    await hub.resolve("chat_open", "b");
    await hub.resolve("chat_send", "made-1", "hi");
    expect(savedShown(host)).toEqual(["beta"]); // "hello world" got its row, but does not match
    await typeIn(await field(host), "WORLD");
    expect(savedShown(host)).toEqual(["hello world"]);
    expect(marks()).toEqual(["hello world:●"]);
  });

  // ---------- found in review (Tester, #61 round 1) ----------

  test("Esc with a modifier, or an input method's own Esc, stays in the field: never a Stop; the box's composing Esc neither", async () => {
    const { hub, host, boxOf } = await shell([row("a")]);
    await send(boxOf(), "question");
    await typeIn(await field(host), "q");
    await key(fieldOf(host)!, { key: "Escape", altKey: true });
    const composing = await key(fieldOf(host)!, { key: "Escape", isComposing: true });
    expect(composing.defaultPrevented).toBe(false); // the input method keeps its Esc
    expect(fieldOf(host)!.value).toBe("q");
    expect(hub.count("chat_stop")).toBe(0);
    await key(boxOf(), { key: "Escape", isComposing: true });
    expect(hub.count("chat_stop")).toBe(0);
    await key(boxOf(), { key: "Escape" }); // an ordinary Esc out of the field still stops (S4)
    expect(hub.count("chat_stop")).toBe(1);
  });

  for (const narrowCase of [false, true]) {
    test(`the new chat becoming ready never pulls focus or typing out of the search field (${narrowCase ? "420" : "1200"} px)`, async () => {
      setNarrow(narrowCase);
      const hub = fakeHub();
      const host = await mountShell(hub);
      await hub.resolve("chat_list", undefined, { chats: [row("a", 0, "Alpha")], next: null });
      await key(window, { key: "f", metaKey: true }); // chat_new still waits
      await typeIn(fieldOf(host)!, "Alp");
      await hub.resolve("chat_new");
      expect(document.activeElement).toBe(fieldOf(host));
      expect(fieldOf(host)!.value).toBe("Alp");
      expect(dom(host).boxOf().value).toBe("");
    });
  }

  test("a mouse click on ✎ while its new chat is open leaves focus in its box, not on the page", async () => {
    const { newRow, boxOf } = await shell([row("a")]);
    boxOf().focus();
    const n = newRow()!;
    await act(async () => {
      n.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }));
      (document.activeElement as HTMLElement | null)?.blur(); // WebKit: a press on a button moves focus to the page
    });
    await click(newRow());
    expect(document.activeElement).toBe(boxOf());
  });

  test("a cleared search's page fails after the next search began: no fail line, and the new search asks for it again", async () => {
    const { hub, host } = await pagedShell(many(60));
    await typeIn(await field(host), "x");
    await typeIn(await field(host), "");
    await typeIn(await field(host), "y");
    expect(pending(hub)).toEqual(["p1"]); // still the first search's page: one at a time
    await hub.reject("chat_list", undefined, "timeout");
    expect(host.querySelector("nav [role=alert]")).toBeNull();
    expect(pending(hub)).toEqual(["p1"]); // asked again, for this search
  });

  test("Show older chats fails while a search is open: the search's fail line (not the list's), Try again asks that page again", async () => {
    const { hub, host } = await pagedShell(many(120));
    await click(moreOf(host));
    await typeIn(await field(host), "chat");
    await hub.reject("chat_list", undefined, "timeout");
    expect(notes(host)).toEqual([FAILED_NOTE + T.error.retry]);
    expect(host.querySelector("nav")!.textContent).not.toContain(T.list.failed);
    expect(savedShown(host)).toHaveLength(50); // what matched stays
    await click(host.querySelector("nav [role=alert] button.act"));
    expect(pending(hub)).toEqual(["p1"]);
    expect(hub.count("chat_list")).toBe(3); // the first page, the failed one, the retry: never the first page again
  });

  test("Enter in the empty field opens the first row", async () => {
    const { hub, host } = await shell([row("a", 0, "alpha"), row("b", 0, "beta")]);
    await key(window, { key: "f", metaKey: true });
    await key(fieldOf(host)!, { key: "Enter" });
    expect(hub.calls.filter(([c]) => c === "chat_open")).toEqual([["chat_open", { chat: "a" }]]);
  });

  test("rows are one line with their mark at the end; 🔍 and × are 32 px targets (working CSS)", () => {
    const css = readFileSync("web/src/styles/app.css", "utf8");
    expect(css).toMatch(/\n\.row \{[^}]*display: flex; align-items: center;/);
    expect(css).toMatch(/\n\.row \.title \{ flex: 1; min-width: 0;/);
    expect(css).toMatch(/\n\.row \.end \{[^}]*display: flex;/); // the 8 px mark is a flex item, so it has its size
    expect(css).toMatch(/\n\.icon \{ width: var\(--control\); height: var\(--control\);/); // every icon button is 32 px (system B), 🔍 and × too
  });

  // ---------- found in review (Tester, #61 round 2) ----------

  test("text replaced by spaces ends the search session as clearing does: an old page failing never marks the next search", async () => {
    for (const failFirst of [false, true]) {
      const { hub, host } = await pagedShell(many(60));
      await typeIn(await field(host), "Alpha");
      if (failFirst) await hub.reject("chat_list", undefined, "timeout"); // the fail line shows for Alpha
      await typeIn(await field(host), " ");
      expect(host.querySelector("nav [role=alert]"), `failFirst ${failFirst}`).toBeNull(); // only spaces: no search
      await typeIn(await field(host), "Beta");
      if (!failFirst) {
        expect(pending(hub)).toEqual(["p1"]); // still Alpha's page: one at a time
        await hub.reject("chat_list", undefined, "timeout");
      }
      expect(host.querySelector("nav [role=alert]"), `failFirst ${failFirst}`).toBeNull();
      expect(pending(hub), `failFirst ${failFirst}`).toEqual(["p1"]); // Beta asks for the page itself
    }
  });

});

describe("S9 overlay title bar: the window's top row", () => {
  test("the list's top row and the chat's header move the window; ◫ is at the right edge of the list's row; nothing else does", async () => {
    const { $, pane } = await shell([row("a")]);
    expect($("nav .chats-top")!.getAttribute("data-tauri-drag-region")).toBe("deep");
    expect($("nav .chats-top")!.lastElementChild!.classList.contains("list-hide")).toBe(true);
    expect(pane()!.querySelector("header")!.getAttribute("data-tauri-drag-region")).toBe("deep");
    // rows, the chat, the box and the bottom bar never move the window
    expect([...document.querySelectorAll("[data-tauri-drag-region]")].map((e) => `${e.tagName}.${e.className}`).sort()).toEqual(["DIV.chats-top bots-top", "HEADER."]);
  });

  test("which top row sits under the traffic lights: the list's while it is beside the chat, else the chat's header", async () => {
    const { $ } = await shell([row("a")]);
    const lights = () => $(".shell")!.getAttribute("data-lights");
    expect(lights()).toBe("list");
    await key(window, { key: "\\", metaKey: true });
    expect(lights()).toBe("header");
    await key(window, { key: "\\", metaKey: true });
    expect(lights()).toBe("list");
  });

  test("at ≤ 560 px the chat's header is always at the window's edge; the drawer's top row moves the window too", async () => {
    setNarrow(true);
    const { $ } = await shell([row("a")]);
    expect($(".shell")!.getAttribute("data-lights")).toBe("header");
    await click($("header .list-toggle"));
    expect($("nav.drawer .chats-top")!.getAttribute("data-tauri-drag-region")).toBe("deep");
    expect($(".shell")!.getAttribute("data-lights")).toBe("header");
  });
});

describe("S9: the chat behind the drawer is inert (Engineering Lead)", () => {
  const inert = () => [...document.querySelectorAll("section.pane")].map((p) => p.hasAttribute("inert"));

  test("420 px: every pane is inert while the drawer is open, and only then; closing it gives focus back to the list button", async () => {
    setNarrow(true);
    const { $, pane, boxOf } = await shell([row("a"), row("b")]);
    expect(inert()).toEqual([false]);
    await click($("header .list-toggle"));
    expect($("nav.drawer")).not.toBeNull();
    expect(inert()).toEqual([true]);
    expect($("nav.drawer")!.closest("[inert]")).toBeNull(); // the drawer itself never is
    boxOf().focus();
    expect(document.activeElement).not.toBe(boxOf()); // the box behind it cannot take focus
    await key($("nav .bot-row")!, { key: "Escape" });
    expect($("nav")).toBeNull();
    expect(inert().every((x) => !x)).toBe(true);
    expect(document.activeElement).toBe(pane()!.querySelector("header .list-toggle"));
  });

  test("1200 px: the list beside the chat never makes it inert", async () => {
    const { $ } = await shell([row("a")]);
    expect($("nav.chats")).not.toBeNull();
    expect(inert().some(Boolean)).toBe(false);
  });
});

describe("picking the open saved chat again (Engineering Lead, #61 follow-up)", () => {
  for (const narrowCase of [true, false]) {
    test(`${narrowCase ? "420 px: ⌘F + Enter on the empty field closes the drawer" : "1200 px: its row"}; focus goes to its box, never to the page`, async () => {
      setNarrow(narrowCase);
      const { hub, host, $, boxOf, rowOf } = await shell([row("a", 0, "alpha"), row("b", 0, "beta")]);
      if (narrowCase) await click($("header .list-toggle"));
      await click(rowOf("alpha")!);
      await hub.resolve("chat_open", "a");
      expect($("nav.drawer")).toBeNull();
      if (narrowCase) {
        await key(boxOf("a"), { key: "f", metaKey: true });
        expect(document.activeElement).toBe(fieldOf(host));
        await key(await field(host), { key: "Enter" });
        expect($("nav")).toBeNull();
      } else {
        rowOf("alpha")!.focus();
        await click(rowOf("alpha")!);
      }
      expect(hub.count("chat_open")).toBe(1); // opened once: nothing else changes
      expect(document.activeElement).toBe(boxOf("a"));
    });
  }
});

describe("picking the open chat while its box is off, and the scrim (Tester, #60)", () => {
  test("420 px: ⌘F + Enter on the chat that is still opening focuses its box (you can type while it opens), and keeps it once it opens", async () => {
    setNarrow(true);
    const { hub, host, $, boxOf, rowOf, pane } = await shell([row("a", 0, "alpha")]);
    await click($("header .list-toggle"));
    await click(rowOf("alpha")!); // chat_open is not answered yet: the box takes text, and sends it once the chat opens
    await key(window, { key: "f", metaKey: true });
    expect(document.activeElement).toBe(fieldOf(host));
    await key(await field(host), { key: "Enter" });
    expect($("nav")).toBeNull();
    expect(document.activeElement).toBe(boxOf("a"));
    await hub.resolve("chat_open", "a");
    expect(document.activeElement).toBe(boxOf("a"));
  });

  test("420 px: ⌘F + Enter on the chat that could not open focuses its Try again", async () => {
    setNarrow(true);
    const { hub, host, $, rowOf, pane } = await shell([row("a", 0, "alpha")]);
    await click($("header .list-toggle"));
    await click(rowOf("alpha")!);
    await hub.reject("chat_open", "a", "timeout");
    await key(window, { key: "f", metaKey: true });
    await key(await field(host), { key: "Enter" });
    expect($("nav")).toBeNull();
    expect(document.activeElement).toBe(pane("a")!.querySelector(".err button.act"));
  });

  test("420 px: a click on the scrim closes the drawer and focuses the list button", async () => {
    setNarrow(true);
    const { $, pane } = await shell([row("a")]);
    await click($("header .list-toggle"));
    (document.activeElement as HTMLElement).blur(); // a mouse press on the scrim moves focus to the page first (WebKit)
    await click($(".scrim")!);
    expect($("nav")).toBeNull();
    expect(document.activeElement).toBe(pane()!.querySelector("header .list-toggle"));
  });
});

describe("saved folder chats (S10)", () => {
  const frow = (chat: string, days: number, title = chat) => ({ ...row(chat, days, title), folder: "/Users/x/Projects/demo-app" });

  test("they join the list by date; one older than the loaded page waits for its page; a folder row opens with its folder fixed", async () => {
    const hub = fakeHub();
    const host = await mountShell(hub);
    await hub.resolve("chat_folders", undefined, { chats: [frow("f-new", 0, "folder today"), frow("f-old", 9, "folder old")], partial: false });
    const { rowsShown, rowOf, pane, $ } = dom(host);
    expect(rowsShown()).toEqual([]); // the text-only list has not loaded: they wait for it
    await hub.resolve("chat_list", undefined, { chats: [row("a", 0, "text today"), row("b", 3, "text 3 days")], next: "p2" });
    await hub.resolve("chat_new");
    expect(rowsShown().map((b) => b.textContent)).toEqual(["text today", "folder today", "text 3 days"]); // same time: after the row already there
    expect($(".folders-short")).toBeNull();
    await click(moreOf(host));
    await hub.resolve("chat_list", undefined, { chats: [row("c", 20, "text 20 days")], next: null });
    expect(rowsShown().map((b) => b.textContent)).toEqual(["text today", "folder today", "text 3 days", "folder old", "text 20 days"]);
    await click(rowOf("folder old"));
    await hub.resolve("chat_open", "f-old", { chat: "f-old", loaded: false, turns: [{ status: "completed", items: [{ kind: "user", text: "q" }, { kind: "answer", text: "a" }] }], lastTurn: 0, folder: "/Users/x/Projects/demo-app" });
    expect(pane()!.querySelector(".folder.fixed")!.textContent).toBe("demo-app");
    expect(pane()!.querySelector("button.folder")).toBeNull();
    expect(hub.count("chat_folders")).toBe(1);
  });

  test("a folder chat already in the list is not added twice; with every page loaded, an older one goes at the end", async () => {
    const hub = fakeHub();
    const host = await mountShell(hub);
    await hub.resolve("chat_list", undefined, { chats: [row("a", 0, "text"), row("f1", 1, "same id")], next: null });
    await hub.resolve("chat_new");
    await hub.resolve("chat_folders", undefined, { chats: [frow("f1", 1, "dup"), frow("f2", 30, "old folder")], partial: false });
    expect(dom(host).rowsShown().map((b) => b.textContent)).toEqual(["text", "same id", "old folder"]);
  });

  test("listing ran out of time or failed: the list says some folder chats may be missing, with Try again; on a system without folder chats it says nothing", async () => {
    let { hub, host } = await shell([row("a", 0)], null);
    await hub.resolve("chat_folders", undefined, { chats: [frow("f1", 1, "found first")], partial: true });
    expect(host.querySelector(".folders-short")!.textContent).toBe(T.list.foldersPartial + T.error.retry);
    expect(dom(host).rowsShown().map((b) => b.textContent)).toEqual(["a", "found first"]); // what was found stays
    // Try again (Tester, #76): all of them are asked for again; the text-only list is not
    await click(host.querySelector(".folders-short button"));
    expect(host.querySelector(".folders-short")).toBeNull();
    expect([hub.count("chat_folders"), hub.count("chat_list")]).toEqual([2, 1]);
    await hub.resolve("chat_folders", undefined, { chats: [frow("f1", 1, "found first"), frow("f2", 2, "found later")], partial: false });
    expect(dom(host).rowsShown().map((b) => b.textContent)).toEqual(["a", "found first", "found later"]);
    expect(host.querySelector(".folders-short")).toBeNull();
    ({ hub, host } = await shell([row("a", 0)], null));
    await hub.reject("chat_folders", undefined, "timeout");
    expect(host.querySelector(".folders-short")!.textContent).toBe(T.list.foldersPartial + T.error.retry);
    await click(host.querySelector(".folders-short button"));
    await hub.resolve("chat_folders", undefined, { chats: [], partial: false });
    expect(host.querySelector(".folders-short")).toBeNull();
    ({ hub, host } = await shell([], { chats: [], partial: true }));
    expect(notes(host)).toEqual([T.list.foldersPartial + T.error.retry]); // not "No saved chats yet" too (Tester #80)
    ({ hub, host } = await shell([row("a", 0)], null));
    await hub.reject("chat_folders", undefined, "unsafe");
    expect(host.querySelector(".folders-short")).toBeNull();
  });

  test("a search before the folder chats came says Searching, never No chats match, and asks for no page; then it finds the folder chat", async () => {
    const { hub, host } = await shell([row("a", 0, "notes")], null);
    await typeIn(await field(host), "demo");
    expect(notes(host)).toEqual([T.search.loading]); // Tester, #76: it said No chats match first
    expect(statusOf(host)).toBe("");
    expect(hub.count("chat_list")).toBe(1);
    await hub.resolve("chat_folders", undefined, { chats: [frow("f1", 1, "demo fix")], partial: false });
    expect(notes(host)).toEqual([]);
    expect(statusOf(host)).toBe(T.search.found(1));
    expect(dom(host).rowsShown().map((b) => b.textContent)).toEqual(["demo fix"]);
  });

  test("with older text chats to load, a search waits for the folder chats before it asks for a page (Tester T3)", async () => {
    const hub = fakeHub();
    const host = await mountShell(hub);
    await hub.resolve("chat_list", undefined, { chats: [row("a", 0, "notes")], next: "p2" });
    await hub.resolve("chat_new");
    await typeIn(await field(host), "demo");
    expect([hub.count("chat_list"), notes(host)]).toEqual([1, [T.search.loading]]); // no page while chat_folders is out
    await hub.resolve("chat_folders", undefined, { chats: [], partial: false });
    expect(hub.count("chat_list")).toBe(2); // now the page
    expect(hub.pending.find((p) => p.cmd === "chat_list")!.args).toEqual({ cursor: "p2" });
  });

  test("a partial folder list: a search with no match says no listed chat matches; a retry that finds less forgets no chat found before (Tester T3)", async () => {
    const hub = fakeHub();
    const host = await mountShell(hub);
    await hub.resolve("chat_list", undefined, { chats: [row("a", 0, "notes")], next: "p2" });
    await hub.resolve("chat_new");
    // the first answer found an old one, waiting for its page
    await hub.resolve("chat_folders", undefined, { chats: [frow("f-old", 30, "demo old")], partial: true });
    expect(dom(host).rowsShown().map((b) => b.textContent)).toEqual(["notes"]);
    await click(host.querySelector(".folders-short button"));
    await hub.resolve("chat_folders", undefined, { chats: [], partial: true }); // the retry ran out of time with none
    await click(moreOf(host));
    await hub.resolve("chat_list", undefined, { chats: [row("b", 40, "text 40 days")], next: null });
    expect(dom(host).rowsShown().map((b) => b.textContent)).toEqual(["notes", "demo old", "text 40 days"]);
    await typeIn(await field(host), "zzz");
    expect(notes(host)).toEqual([T.list.foldersPartial + T.error.retry, T.search.noMatchShort("zzz")]);
    expect(statusOf(host)).toBe(T.search.noMatchShort("zzz"));
  });

  test("a new chat moved to another folder while the window left it: the old chat is let go once and the new one too (Tester, #76)", async () => {
    const hub = fakeHub();
    const host = await mountShell(hub);
    await hub.resolve("chat_list", undefined, { chats: [row("s1", 1, "saved")], next: null });
    await hub.resolve("chat_new", undefined, { chat: "n1", folder: "/Users/x/Projects/demo-app" });
    await hub.resolve("chat_folders", undefined, { chats: [], partial: false });
    const { pane, rowOf } = dom(host);
    await click(pane()!.querySelector("button.folder"));
    await click([...host.querySelectorAll("[role=menuitemradio]")].find((i) => i.textContent!.startsWith(T.folder.none)) ?? null);
    expect(hub.pending.map((p) => p.cmd)).toEqual(["chat_check_account", "chat_mcp_servers", "chat_new"]); // the move waits for Codex (the folder chat checks account and MCP servers off the start path)
    await click(rowOf("saved")); // the new chat (nothing sent) leaves the screen meanwhile
    await hub.resolve("chat_new", undefined, { chat: "n2" });
    expect(hub.calls.filter(([c]) => c === "chat_release")).toEqual([["chat_release", { chat: "n1" }], ["chat_release", { chat: "n2" }]]);
  });

  test("a new chat moved to another folder: the old chat is let go once, the new one stays", async () => {
    const hub = fakeHub();
    const host = await mountShell(hub);
    await hub.resolve("chat_list", undefined, { chats: [], next: null });
    await hub.resolve("chat_new", undefined, { chat: "n1", folder: "/Users/x/Projects/demo-app" });
    await hub.resolve("chat_folders", undefined, { chats: [], partial: false });
    const { pane } = dom(host);
    await click(pane()!.querySelector("button.folder"));
    await click([...host.querySelectorAll("[role=menuitemradio]")].find((i) => i.textContent!.startsWith(T.folder.none)) ?? null);
    await hub.resolve("chat_new", undefined, { chat: "n2" });
    expect(hub.calls.filter(([c]) => c === "chat_release")).toEqual([["chat_release", { chat: "n1" }]]);
    expect(pane()!.querySelector("button.folder")!.textContent).toBe(T.folder.none);
  });

  test("pre-warmed claude_status shows Claude models at once with no Checking Claude… and refreshes in the background", async () => {
    const hub = fakeHub();
    const host = await mountShell(hub, MAX_PANES, true);
    const { $, newRow, rowOf } = dom(host);
    expect(hub.count("claude_status")).toBe(1);
    await hub.resolve("claude_status", undefined, "ready");
    await hub.resolve("chat_list", undefined, { chats: [row("a")], next: null });
    await hub.resolve("chat_new");
    await hub.resolve("chat_folders", undefined, NO_FOLDERS);

    await click($(".pick-in[aria-haspopup=menu]"));
    await click($('[role="tab"][data-provider="claude"]'));
    expect(host.textContent).not.toContain(T.claude.checking);
    expect([...host.querySelectorAll('[role="menuitemradio"]')].some((i) => i.textContent?.includes("Haiku"))).toBe(true);
    expect(hub.count("claude_status")).toBe(2);
    expect(hub.calls.filter(([c]) => c === "claude_status").at(-1)?.[1]).toEqual({ refresh: true });
    await hub.resolve("claude_status", undefined, "signed_out");
    expect($('[data-claude="out"]')).not.toBeNull();

    // Leave to saved chat then open a fresh New chat pane: latest status ("signed_out") shows at once, no Checking Claude…
    await click(rowOf("a"));
    await hub.resolve("chat_open", "a");
    await click(newRow());
    await hub.resolve("chat_new");
    await click($(".pick-in[aria-haspopup=menu]"));
    await click($('[role="tab"][data-provider="claude"]'));
    expect(host.textContent).not.toContain(T.claude.checking);
    expect($('[data-claude="out"]')).not.toBeNull();
    await hub.resolve("claude_status", undefined, "ready");
    expect([...host.querySelectorAll('[role="menuitemradio"]')].some((i) => i.textContent?.includes("Haiku"))).toBe(true);
  });

  test("a folder chat checks account off the critical path and Try again passes retrySignIn on chat_open", async () => {
    const hub = fakeHub();
    const host = await mountShell(hub);
    const { pane } = dom(host);
    await hub.resolve("chat_list", undefined, { chats: [], next: null });
    await hub.resolve("chat_new", undefined, { chat: "f1", folder: "/Users/x/Projects/demo-app" });
    await hub.resolve("chat_folders", undefined, NO_FOLDERS);
    expect(hub.has("chat_check_account", "f1")).toBe(true);
    await hub.reject("chat_check_account", "f1", "not_signed_in");
    expect(pane()!.querySelector(".err")?.textContent).toContain(T.error.not_signed_in.title);

    await click(pane()!.querySelector(".err button.act"));
    expect(hub.calls.filter(([c]) => c === "chat_open").at(-1)).toEqual(["chat_open", { chat: "f1", retrySignIn: true }]);
    await hub.resolve("chat_open", "f1", { chat: "f1", loaded: false, turns: [], lastTurn: 0, folder: "/Users/x/Projects/demo-app" });
    await hub.resolve("chat_check_account", "f1");
    expect(pane()!.querySelector(".err")).toBeNull();
  });
});
