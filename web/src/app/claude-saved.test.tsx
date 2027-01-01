// Saved Claude chats on screen: in the list after a restart, opened with their messages, continued, deleted. A fake
// Tauri stands in for Rust (the contract of feat/claude-saved-chats); never real Claude.
import { describe, expect, onTestFinished, test } from "vitest";
import { MAX_PANES } from "./Chats.tsx";
import { T } from "../copy/strings.ts";
import type { ChatRow } from "../features/chat/chat.ts";
import { resetModelList } from "../features/model-picker/modelpick.ts";
import { at, click, dom, fakeHub, type Hub, key, chatsPanel, mountShell, NO_FOLDERS, row, send, type, typeIn, useHarness } from "../lib/test/chat-harness.tsx";

useHarness();

const claude = (chat: string, days: number, title: string): ChatRow => ({ ...row(chat, days, title), engine: "claude" });
const saved = (chat: string, q = "old question", a = "old answer") => ({
  chat, engine: "claude", model: "claude-haiku-5-5", loaded: false, lastTurn: 1,
  turns: [{ status: "completed", items: [{ kind: "user", text: q }, { kind: "answer", text: a }] }],
});

/** The window just after a restart: `rows` in the first page */
async function restart(rows: ChatRow[], { next = null as string | null, maxPanes = MAX_PANES } = {}) {
  const hub = fakeHub();
  const host = await mountShell(hub, maxPanes, true);
  await hub.resolve("chat_list", undefined, { chats: rows, next });
  await hub.resolve("chat_new");
  await hub.resolve("chat_folders", undefined, NO_FOLDERS);
  return { hub, host, ...dom(host) };
}
/** Opens the saved Claude chat `chat` by its row */
async function open(w: Awaited<ReturnType<typeof restart>>, chat: string, title: string) {
  await click(w.rowOf(title));
  await w.hub.resolve("chat_open", chat, saved(chat));
}
const titles = (w: { rowsShown: () => HTMLButtonElement[] }) => w.rowsShown().map((b) => b.querySelector(".title")!.textContent);
const youOf = (pane: Element | null) => [...pane!.querySelectorAll(".you")].map((e) => e.textContent);
const sends = (hub: Hub) => hub.calls.filter(([c]) => c === "chat_send").map(([, a]) => a);
const released = (hub: Hub, chat: string) => hub.calls.filter(([c, a]) => c === "chat_release" && a?.chat === chat).length;
const you = (text: string) => `${T.you}${text}`;

describe("saved Claude chats after a restart", () => {
  test("their rows: Claude icon, title, date group, found by search; rows with no engine are Codex", async () => {
    const w = await restart([row("a", 0, "Codex today"), row("b", 3, "Codex older"), claude("c", 1, "Claude yesterday")]);
    expect(titles(w)).toEqual(["Codex today", "Claude yesterday", "Codex older"]); // time order across engines
    const icon = (t: string) => w.rowOf(t)!.querySelector('svg[data-engine="claude"]');
    expect(icon("Claude yesterday")!.getAttribute("aria-label")).toBe("Claude");
    expect(icon("Codex today")).toBeNull();
    expect(w.rowOf("Claude yesterday")!.closest("section")!.getAttribute("aria-label")).toBe(T.list.group.yesterday);
    const field = w.$<HTMLInputElement>('input[type="search"]')!;
    const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
    const { act } = await import("react");
    await act(async () => { set.call(field, "claude"); field.dispatchEvent(new Event("input", { bubbles: true })); });
    expect(titles(w)).toEqual(["Claude yesterday"]);
  });

  test("every chat row starts with its engine's icon, Archived rows too; New chat and the Archived entry have none", async () => {
    const w = await restart([row("a", 0, "Codex chat"), claude("c", 1, "Claude chat")]);
    const icons = () => w.rowsShown().map((b) => [b.firstElementChild!.getAttribute("data-engine"), b.firstElementChild!.getAttribute("aria-label"), b.querySelectorAll("svg.eng").length]);
    expect(icons()).toEqual([["codex", "Codex", 1], ["claude", "Claude", 1]]);
    expect(w.newRow()!.querySelector("svg.eng")).toBeNull();
    expect(w.$("button.archived-row")!.querySelector("svg")).toBeNull();
  });

  test("a Claude chat older than the loaded page waits for its page, keeps time order, and is one row", async () => {
    // Rust sends every Claude chat with the first page, in no order with Codex's
    const w = await restart([claude("old", 9, "Claude old"), row("a", 0, "A"), row("b", 4, "B"), claude("new", 2, "Claude new")], { next: "p2" });
    expect(titles(w)).toEqual(["A", "Claude new", "B"]);
    await click(w.$("button.more"));
    await w.hub.resolve("chat_list", undefined, { chats: [row("c", 6, "C"), row("d", 12, "D")], next: null });
    expect(titles(w)).toEqual(["A", "Claude new", "B", "C", "Claude old", "D"]);
  });

  test("with no Codex chat at all, the Claude chats show, newest first", async () => {
    const w = await restart([claude("x", 5, "Older"), claude("y", 1, "Newer")]);
    expect(titles(w)).toEqual(["Newer", "Older"]);
    expect(w.$("nav")!.textContent).not.toContain(T.list.empty);
  });

  test("a live Claude chat that the list also holds is one row", async () => {
    const hub = fakeHub();
    const host = await mountShell(hub, MAX_PANES, true);
    const { $, boxOf, rowsShown } = dom(host);
    await hub.resolve("chat_new");
    await click($(".pick-in[aria-haspopup=menu]"));
    await hub.resolve("claude_status", undefined, "ready");
    await click($('[role="tab"][data-provider="claude"]')); // S16: Claude's models are under its mark
    await click([...host.querySelectorAll('[role="menuitemradio"]')].find((i) => i.textContent?.includes("Haiku")) ?? null);
    await hub.resolve("chat_new", undefined, { chat: "claude-1" });
    await send(boxOf(), "Live question");
    await hub.piece({ chat: "claude-1", turn: 1, item: "i", text: "hi" });
    await hub.resolve("chat_list", undefined, { chats: [claude("claude-1", 0, "Live question"), row("a", 1, "A")], next: null });
    await hub.resolve("chat_folders", undefined, NO_FOLDERS);
    expect(rowsShown().map((b) => b.querySelector(".title")!.textContent)).toEqual(["Live question", "A"]);
    await click(rowsShown()[0]);
    expect(hub.count("chat_open")).toBe(0); // its own pane, not opened again
  });
});

describe("open and continue", () => {
  test("its messages, Ask Claude, its model as fixed text; no Codex checks; then it sends to that chat", async () => {
    const w = await restart([claude("c", 1, "Claude chat")]);
    const before = w.hub.calls.length;
    await click(w.rowOf("Claude chat"));
    // before it has opened it already reads as Claude's
    expect(w.boxOf("c").placeholder).toBe(T.claude.placeholder);
    expect(w.pane("c")!.querySelector(".pick-in")).toBeNull();
    expect(w.pane("c")!.querySelector("header .status")!.textContent).toContain("Claude ·");
    expect(w.pane("c")!.textContent).not.toContain(T.claude.emptyTitle);
    await w.hub.resolve("chat_open", "c", saved("c"));
    const pane = w.pane("c")!;
    expect(youOf(pane)).toEqual([you("old question")]);
    expect(pane.textContent).toContain("old answer");
    const model = pane.querySelector(".pick-in")!;
    expect(model.textContent).toBe("Claude Haiku 5.5");
    expect(model.hasAttribute("data-locked")).toBe(true);
    expect(w.hub.calls.slice(before).map(([c]) => c).filter((c) => c !== "chat_release")).toEqual(["chat_open", "claude_models_list"]); // S23: Claude's own level list (no Codex call)
    await send(w.boxOf("c"), "next");
    expect(sends(w.hub)).toEqual([{ text: "next", chat: "c" }]);
    await w.hub.resolve("chat_send", "c", "new answer");
    expect(pane.textContent).toContain("new answer");
    expect(titles(w)).toEqual(["Claude chat"]);
    expect(w.rowOf("Claude chat")!.closest("section")!.getAttribute("aria-label")).toBe(T.list.group.today);
  });

  test("S37: a saved chat on a model the app doesn't know shows as itself, and no row is checked", async () => {
    resetModelList(); // the list is one for the whole window
    onTestFinished(resetModelList);
    const w = await restart([claude("c", 1, "Claude chat")]);
    await click(w.rowOf("Claude chat"));
    await w.hub.resolve("chat_open", "c", { ...saved("c"), model: "claude-other-9" });
    await w.hub.resolve("claude_models_list", undefined, { models: [{ id: "claude-sonnet-5-6", name: "Claude Sonnet 5.6", isDefault: true, defaultEffort: "medium", efforts: [{ effort: "medium" }] }] });
    // this harness answers no `chat_model`: the chat's own model has to hold, not the list's default
    expect(w.pane("c")!.querySelector(".pick-in")!.textContent).toBe("claude-other-9");
    expect(w.pane("c")!.querySelector(".pick-in[aria-haspopup=menu]")).toBeNull(); // no menu, so no row is checked
  });

  test("sent while it still opens, then you switch away: it goes to the Claude chat only, once, after its history", async () => {
    const w = await restart([claude("c", 1, "Claude chat"), row("a", 2, "Codex chat")]);
    await click(w.rowOf("Claude chat"));
    await send(w.boxOf("c"), "wait for me");
    await click(w.rowOf("Codex chat"));
    await w.hub.resolve("chat_open", "a");
    expect(sends(w.hub)).toEqual([]);
    await w.hub.resolve("chat_open", "c", saved("c"));
    expect(sends(w.hub)).toEqual([{ text: "wait for me", chat: "c" }]);
    expect(released(w.hub, "c")).toBe(0);
    expect(youOf(w.pane("c"))).toEqual([you("old question"), you("wait for me")]);
    expect(youOf(w.pane("a"))).toEqual([]);
  });

  test("switch chats while Claude resumes: the answer stays in its chat, which is never let go meanwhile", async () => {
    const w = await restart([claude("c", 1, "Claude chat"), row("a", 2, "Codex chat")]);
    await open(w, "c", "Claude chat");
    await send(w.boxOf("c"), "slow one");
    await click(w.rowOf("Codex chat"));
    await w.hub.resolve("chat_open", "a");
    expect(released(w.hub, "c")).toBe(0);
    await w.hub.piece({ chat: "c", turn: 2, item: "i", text: "claude says" });
    await w.hub.resolve("chat_send", "c", "claude says");
    expect(w.pane("c")!.textContent).toContain("claude says");
    expect(w.pane("a")!.textContent).not.toContain("claude says");
    expect(released(w.hub, "c")).toBe(1); // done and hidden: let go as a Codex chat is
    await click(w.rowOf("Claude chat"));
    await send(w.boxOf("c"), "after release");
    expect(w.hub.count("chat_open")).toBe(2); // not opened again: chat_send resumes it
    expect(sends(w.hub).at(-1)).toEqual({ text: "after release", chat: "c" });
  });

  test("a hidden Claude chat that holds a draft is not let go; without one it is, and the cap may drop it", async () => {
    const w = await restart([claude("c", 1, "C1"), claude("d", 2, "C2"), row("a", 3, "A")], { maxPanes: 2 });
    await open(w, "c", "C1");
    await type(w.boxOf("c"), "half typed");
    await open(w, "d", "C2");
    expect(released(w.hub, "c")).toBe(0);
    await click(w.rowOf("A"));
    await w.hub.resolve("chat_open", "a");
    expect(released(w.hub, "c")).toBe(0);
    expect(w.pane("c")).not.toBeNull(); // the cap passes over it
    expect(w.pane("d")).toBeNull(); // the quiet one went
    expect(released(w.hub, "d")).toBe(1);
    await click(w.rowOf("C2"));
    expect(w.hub.has("chat_open", "d")).toBe(true); // dropped: opened again
    expect(w.boxOf("c").value).toBe("half typed");
  });
});

describe("rename, archive, unarchive, and delete", () => {
  test("F2 renames a Claude chat, Archive moves it to Archived keeping its draft, and Unarchive reopens it", async () => {
    const w = await restart([claude("c", 1, "Claude chat"), row("a", 2, "Codex chat")]);
    await open(w, "c", "Claude chat");
    const rowC = w.rowOf("Claude chat")!;
    await key(rowC, { key: "F2" });
    const rename = w.$<HTMLInputElement>("input.rename")!;
    expect(document.activeElement).toBe(rename);
    await typeIn(rename, "Renamed Claude");
    await key(rename, { key: "Enter" });
    expect(w.hub.calls.at(-1)).toEqual(["chat_rename", { chat: "c", name: "Renamed Claude" }]);
    await w.hub.resolve("chat_rename", "c", "Renamed Claude");
    expect(w.rowOf("Renamed Claude")?.getAttribute("aria-current")).toBe("true");
    await type(w.boxOf("c"), "Claude draft");

    const item = () => chatsPanel(w.host)!.querySelector('li[data-managed-chat="c"]');
    await click(item()!.querySelector("button.row-more"));
    expect([...item()!.querySelectorAll('[role="menuitem"]')].map((b) => b.textContent)).toEqual([
      `${T.manage.rename}F2`,
      T.manage.archive,
      `${T.manage.deleteMenu}⌘⌫`,
    ]);
    await click([...item()!.querySelectorAll('[role="menuitem"]')].find((b) => b.textContent === T.manage.archive) ?? null);
    expect(w.hub.calls.at(-1)).toEqual(["chat_archive", { chat: "c" }]);
    await w.hub.resolve("chat_archive", "c");
    expect(w.rowOf("Renamed Claude")).toBeNull();
    expect(w.pane("c")).toBeNull();
    expect(released(w.hub, "c")).toBe(0); // Rust already closed it
    expect(chatsPanel(w.host)!.querySelector(".archived-row")!.textContent).toContain(`${T.manage.archived} · 1`);

    await click(chatsPanel(w.host)!.querySelector(".archived-row"));
    expect(w.rowOf("Renamed Claude")!.querySelector('svg[data-engine="claude"]')?.getAttribute("aria-label")).toBe("Claude");
    await click(item()!.querySelector("button.row-more"));
    expect([...item()!.querySelectorAll('[role="menuitem"]')].map((b) => b.textContent)).toEqual([
      T.manage.unarchive,
      `${T.manage.deleteMenu}⌘⌫`,
    ]);
    await click([...item()!.querySelectorAll('[role="menuitem"]')].find((b) => b.textContent === T.manage.unarchive) ?? null);
    expect(w.hub.calls.at(-1)).toEqual(["chat_unarchive", { chat: "c" }]);
    await w.hub.resolve("chat_unarchive", "c");
    expect(w.rowOf("Renamed Claude")).toBeNull();

    await click(chatsPanel(w.host)!.querySelector(".back"));
    expect(w.rowOf("Renamed Claude")).not.toBeNull();
    await click(w.rowOf("Renamed Claude"));
    await w.hub.resolve("chat_open", "c", saved("c"));
    expect(w.boxOf("c").value).toBe("Claude draft");
    expect(w.pane("c")!.querySelector(".pick-in")?.textContent).toBe("Claude Haiku 5.5");
  });

  test("the delete confirm suggests Archive for active Claude chats, and deleting an archived Claude chat passes archived: true", async () => {
    const w = await restart([claude("c", 1, "Claude chat"), row("a", 2, "Codex chat")]);
    await open(w, "c", "Claude chat");
    const item = () => chatsPanel(w.host)!.querySelector('li[data-managed-chat="c"]');
    await click(item()!.querySelector("button.row-more"));
    await click([...item()!.querySelectorAll('[role="menuitem"]')].find((b) => b.textContent?.startsWith(T.manage.deleteMenu)) ?? null);
    const dialog = item()!.querySelector('[role="alertdialog"]')!;
    expect(dialog.querySelector("p")!.textContent).toBe(`${T.manage.permanent} ${T.manage.archiveInstead}`);
    await click(dialog.querySelector("button.danger"));
    expect(w.hub.calls.at(-1)).toEqual(["chat_delete", { chat: "c", archived: false }]);
    await w.hub.resolve("chat_delete");
    expect(titles(w)).toEqual(["Codex chat"]);
    expect(w.pane("c")).toBeNull();
    expect(released(w.hub, "c")).toBe(0);
    expect(w.newRow()!.getAttribute("aria-current")).toBe("true");
  });

  test("archived Claude rows from chat_list can be deleted with archived: true", async () => {
    const hub = fakeHub();
    const baseInvoke = hub.api.invoke;
    const archivedApi = {
      ...hub.api,
      invoke: <T,>(cmd: string, args?: Record<string, unknown>) => {
        if (cmd === "chat_list" && args?.archived === true) {
          return Promise.resolve({ chats: [claude("ca", 2, "Archived Claude")], next: null } as T);
        }
        return baseInvoke<T>(cmd, args);
      },
    };
    const { createRoot } = await import("react-dom/client");
    const { act } = await import("react");
    const { App } = await import("./Chats.tsx");
    const { roots } = await import("../lib/test/chat-harness.tsx");
    const host = document.createElement("div");
    document.body.append(host);
    const root = createRoot(host);
    roots.push({ root, host });
    await act(async () => root.render(<App api={archivedApi} maxPanes={MAX_PANES} allowClaude />));
    const { $, rowOf } = dom(host);
    await hub.resolve("chat_list", undefined, { chats: [], next: null });
    await hub.resolve("chat_new");
    await hub.resolve("chat_folders", undefined, NO_FOLDERS);

    await click(chatsPanel(host)!.querySelector(".archived-row"));
    expect(rowOf("Archived Claude")!.querySelector('svg[data-engine="claude"]')).not.toBeNull();
    await click(chatsPanel(host)!.querySelector('li[data-managed-chat="ca"] button.row-more'));
    await click([...host.querySelectorAll('[role="menuitem"]')].find((b) => b.textContent?.startsWith(T.manage.deleteMenu)) ?? null);
    await click($('[role="alertdialog"] button.danger'));
    expect(hub.calls.at(-1)).toEqual(["chat_delete", { chat: "ca", archived: true }]);
    await hub.resolve("chat_delete", "ca");
    expect(rowOf("Archived Claude")).toBeNull();
  });

  test("S37: a Claude chat that can't be deleted says so without naming Codex, and stays", async () => {
    const w = await restart([claude("c", 1, "Claude chat")]);
    const item = () => chatsPanel(w.host)!.querySelector('li[data-managed-chat="c"]')!;
    await click(item().querySelector("button.row-more"));
    await click([...item().querySelectorAll('[role="menuitem"]')].find((b) => b.textContent?.startsWith(T.manage.deleteMenu)) ?? null);
    await click(item().querySelector("button.danger"));
    await w.hub.reject("chat_delete", "c", "internal");
    expect(item().querySelector('[role="alert"] p')!.textContent).toBe("Couldn’t delete it. Try again.");
    expect(titles(w)).toEqual(["Claude chat"]);
  });

  test("S37: a Codex chat that can't be deleted keeps Codex's words", async () => {
    const w = await restart([row("a", 1, "Codex chat")]);
    const item = () => chatsPanel(w.host)!.querySelector('li[data-managed-chat="a"]')!;
    await click(item().querySelector("button.row-more"));
    await click([...item().querySelectorAll('[role="menuitem"]')].find((b) => b.textContent?.startsWith(T.manage.deleteMenu)) ?? null);
    await click(item().querySelector("button.danger"));
    await w.hub.reject("chat_delete", "a", "internal");
    expect(item().querySelector('[role="alert"] p')!.textContent).toBe(T.manage.couldNot("delete", T.manage.wait));
    expect(T.manage.wait).toContain("Codex");
  });

  test("S37: a Claude chat that can't be renamed, archived or unarchived says so without naming Codex", async () => {
    const w = await restart([claude("c", 1, "Claude chat")]);
    const item = () => chatsPanel(w.host)!.querySelector('li[data-managed-chat="c"]')!;
    const pick = async (label: string) => {
      await click(item().querySelector("button.row-more"));
      await click([...item().querySelectorAll('[role="menuitem"]')].find((b) => b.textContent === label) ?? null);
    };
    const said = () => item().querySelector('[role="alert"] p')!.textContent;
    await key(w.rowOf("Claude chat")!, { key: "F2" });
    await typeIn(w.$<HTMLInputElement>("input.rename")!, "Other name");
    await key(w.$<HTMLInputElement>("input.rename")!, { key: "Enter" });
    await w.hub.reject("chat_rename", "c", "internal");
    expect(said()).toBe("Couldn’t rename it. Try again.");
    await pick(T.manage.archive);
    await w.hub.reject("chat_archive", "c", "internal");
    expect(said()).toBe("Couldn’t archive it. Try again.");
    await pick(T.manage.archive);
    await w.hub.resolve("chat_archive", "c");
    await click(chatsPanel(w.host)!.querySelector(".archived-row"));
    await pick(T.manage.unarchive);
    await w.hub.reject("chat_unarchive", "c", "internal");
    expect(said()).toBe("Couldn’t unarchive it. Try again.");
  });

  test("S37: a Claude chat refused when it opens names Claude, not Codex", async () => {
    const w = await restart([claude("c", 1, "Claude chat")]);
    await click(w.rowOf("Claude chat"));
    await w.hub.reject("chat_open", "c", "unsafe");
    expect(w.pane("c")!.querySelector("[role=alert] p")!.textContent).toBe("Claude refused this app’s safe settings for this chat.");
  });

  test("S37: a Codex chat refused when it opens keeps Codex's words", async () => {
    const w = await restart([row("a", 1, "Codex chat")]);
    await click(w.rowOf("Codex chat"));
    await w.hub.reject("chat_open", "a", "unsafe");
    const said = w.pane("a")!.querySelector("[role=alert] p")!.textContent;
    expect(said).toContain("Codex");
    expect(said).not.toContain("Claude");
  });

  test("while Claude answers, Archive and Delete wait", async () => {
    const w = await restart([claude("c", 1, "Claude chat")]);
    await open(w, "c", "Claude chat");
    await send(w.boxOf("c"), "q");
    await click(chatsPanel(w.host)!.querySelector('li[data-managed-chat="c"] button.row-more'));
    const items = [...w.host.querySelectorAll<HTMLButtonElement>('li[data-managed-chat="c"] [role="menuitem"]')];
    expect(items.find((b) => b.textContent === T.manage.archive)!.disabled).toBe(true);
    expect(items.find((b) => b.textContent?.startsWith(T.manage.deleteMenu))!.disabled).toBe(true);
  });
});

describe("when a send does not work", () => {
  async function sent() {
    const w = await restart([claude("c", 1, "Claude chat")]);
    await w.hub.resolve("claude_status", undefined, "ready");
    await open(w, "c", "Claude chat");
    await send(w.boxOf("c"), "my question");
    return w;
  }

  test("Claude couldn't answer: Send again goes to the same chat, which stays usable", async () => {
    const w = await sent();
    await w.hub.reject("chat_send", "c", "claude_answer_failed");
    const pane = w.pane("c")!;
    expect(pane.textContent).toContain(T.claude.answerFailed.title);
    expect(pane.textContent).toContain(T.claude.answerFailed.body);
    expect(w.boxOf("c").disabled).toBe(false);
    await click([...pane.querySelectorAll("button")].find((b) => b.textContent === T.error.resend) ?? null);
    expect(sends(w.hub)).toEqual([{ text: "my question", chat: "c" }, { text: "my question", chat: "c" }]);
    await w.hub.resolve("chat_send", "c", "now it works");
    expect(pane.textContent).toContain("now it works");
  });

  test("a send refused because of the chat's folder says it is the folder, not that Claude failed", async () => {
    const w = await sent();
    await w.hub.reject("chat_send", "c", "folder_refused", { why: "symlink" });
    const card = w.pane("c")!.querySelector("[role=alert]")!;
    expect(card.querySelector("h2")!.textContent).toBe(T.error.folderGoneTitle);
    expect(card.querySelector("p")!.textContent).toBe(T.error.folderGone(T.folder.why.symlink));
    await click(card.querySelector("button"));
    expect(sends(w.hub).at(-1)).toEqual({ text: "my question", chat: "c" });
  });

  test("Claude couldn't start: the card says it never got the message, and Send again goes to the same chat", async () => {
    const w = await sent();
    await w.hub.reject("chat_send", "c", "claude_start_failed");
    const pane = w.pane("c")!;
    expect(pane.querySelector("[role=alert]")!.textContent).toContain(T.claude.startFailedCard.title);
    expect(pane.querySelector("[role=alert]")!.textContent).toContain(T.claude.startFailedCard.body);
    expect(pane.textContent).not.toContain(T.claude.answerFailed.title); // not the answer-failed card
    expect(w.boxOf("c").disabled).toBe(false);
    await click([...pane.querySelectorAll("button")].find((b) => b.textContent === T.error.resend) ?? null);
    expect(sends(w.hub)).toEqual([{ text: "my question", chat: "c" }, { text: "my question", chat: "c" }]);
    await w.hub.resolve("chat_send", "c", "now it works");
    expect(pane.textContent).toContain("now it works");
  });

  test("a new model that does not start: the card says the chat stays on its old model (S37)", async () => {
    const w = await sent();
    await w.hub.reject("chat_send", "c", "claude_model_failed");
    const card = w.pane("c")!.querySelector("[role=alert]")!;
    expect(card.querySelector("h2")!.textContent).toBe("Claude couldn’t start the new model");
    expect(card.querySelector("p")!.textContent).toBe("This chat is still on its old model. Send again to get a reply from it.");
    await click([...card.querySelectorAll("button")].find((b) => b.textContent === T.error.resend) ?? null);
    expect(sends(w.hub)).toEqual([{ text: "my question", chat: "c" }, { text: "my question", chat: "c" }]);
  });

  test("an error with no words of its own is still Claude's, never Codex's", async () => {
    const w = await sent();
    await w.hub.reject("chat_send", "c", "internal");
    expect(w.pane("c")!.textContent).toContain(T.claude.answerFailed.title);
    expect(w.pane("c")!.querySelector("[role=alert]")!.textContent).not.toContain("Codex");
  });

  test("Claude declined the message: its own card with no button, and the next message goes", async () => {
    const w = await sent();
    await w.hub.reject("chat_send", "c", "claude_refused");
    const card = w.pane("c")!.querySelector("[role=alert]")!;
    expect(card.querySelector("h2")!.textContent).toBe(T.claude.refused.title);
    expect(card.querySelector("p")!.textContent).toBe(T.claude.refused.body);
    expect(card.querySelector("button")).toBeNull();
    await send(w.boxOf("c"), "another way");
    expect(sends(w.hub)).toHaveLength(2);
  });

  test("Claude too slow to stop: said so, and the next message goes", async () => {
    const w = await sent();
    await click(w.pane("c")!.querySelector("button.stop"));
    await w.hub.reject("chat_send", "c", "claude_answer_failed");
    expect(w.pane("c")!.textContent).toContain(T.claude.closed.stopfail.body);
    await send(w.boxOf("c"), "again");
    expect(sends(w.hub)).toHaveLength(2);
  });

  test("the chat can't go on: the closed card and the box off", async () => {
    const w = await sent();
    await w.hub.reject("chat_send", "c", "unsafe");
    expect(w.pane("c")!.textContent).toContain(T.claude.closed.lost.title);
    expect(w.boxOf("c").disabled).toBe(true);
  });

  test("three Claude chats answering: the message is back in the box with the card; sending again clears it", async () => {
    const w = await sent();
    await w.hub.reject("chat_send", "c", "claude_max_chats");
    expect(youOf(w.pane("c"))).toEqual([you("old question")]);
    expect(w.boxOf("c").value).toBe("my question");
    expect(w.pane("c")!.querySelector('[data-closed="full"]')).not.toBeNull();
    await key(w.boxOf("c"), { key: "Enter" });
    expect(w.pane("c")!.querySelector('[data-closed="full"]')).toBeNull();
    expect(sends(w.hub)).toHaveLength(2);
  });

  test("not signed in: the sign-in card, the message kept; after signing in it sends", async () => {
    const w = await sent();
    await w.hub.reject("chat_send", "c", "claude_not_ready");
    const pane = w.pane("c")!;
    expect(pane.querySelector("[data-sign-in]")).not.toBeNull();
    expect(youOf(pane)).toEqual([you("old question")]);
    expect(w.boxOf("c").value).toBe("my question");
    expect(w.boxOf("c").disabled).toBe(true);
    expect(w.hub.count("claude_sign_in")).toBe(0); // the browser opens only on a click
    await click(pane.querySelector("[data-sign-in] .act"));
    await w.hub.resolve("claude_download", undefined, "signed_out"); // a no-op unless a new app version needs it
    await w.hub.resolve("claude_sign_in", undefined, "ready");
    expect(pane.querySelector("[data-sign-in]")).toBeNull();
    expect(w.boxOf("c").value).toBe("my question");
    await key(w.boxOf("c"), { key: "Enter" });
    expect(sends(w.hub)).toEqual([{ text: "my question", chat: "c" }, { text: "my question", chat: "c" }]);
  });

  test("only Claude was missing and the sign-in is still good: the download ends it, no browser, and it sends", async () => {
    const w = await sent();
    await w.hub.reject("chat_send", "c", "claude_not_ready");
    const pane = w.pane("c")!;
    await click(pane.querySelector("[data-sign-in] .act"));
    await w.hub.resolve("claude_download", undefined, "ready");
    expect(w.hub.count("claude_sign_in")).toBe(0);
    expect(pane.querySelector("[data-sign-in]")).toBeNull();
    expect(pane.querySelector("header .status")!.textContent).toContain("Claude · Ready");
    await key(w.boxOf("c"), { key: "Enter" });
    expect(sends(w.hub)).toEqual([{ text: "my question", chat: "c" }, { text: "my question", chat: "c" }]);
  });

  test("the server said signed out: the browser sign-in opens even when the download answers ready", async () => {
    const w = await sent();
    await w.hub.reject("chat_send", "c", "claude_signed_out");
    await click(w.pane("c")!.querySelector("[data-sign-in] .act"));
    await w.hub.resolve("claude_download", undefined, "ready");
    expect(w.hub.count("claude_sign_in")).toBe(1);
  });

  test("the sign-in was revoked while the app said Ready: the turn ends as claude_signed_out, the card opens, the message is back in the box with the line; signing in clears the line and it sends", async () => {
    const w = await sent();
    await w.hub.reject("chat_send", "c", "claude_signed_out");
    const pane = w.pane("c")!;
    expect(pane.querySelector("[data-sign-in]")).not.toBeNull();
    expect(youOf(pane)).toEqual([you("old question")]); // the unanswered turn is gone from the screen, as for claude_not_ready
    expect(pane.textContent).not.toContain(T.claude.answerFailed.title); // not the general error
    expect(w.boxOf("c").value).toBe("my question");
    const line = pane.querySelector<HTMLElement>("footer .hint")!;
    expect(line.textContent).toBe(T.notice.claude_signed_out);
    expect(line.getAttribute("role")).toBe("alert");
    expect(line.className).toBe("hint");
    expect(pane.querySelector("header .status")!.textContent).toBe(`Claude · ${T.claude.signIn.status}`); // not "Ready" next to the card
    expect(w.hub.count("claude_sign_in")).toBe(0);
    await click(pane.querySelector("[data-sign-in] .act"));
    await w.hub.resolve("claude_download", undefined, "signed_out");
    await w.hub.resolve("claude_sign_in", undefined, "ready");
    expect(pane.querySelector("[data-sign-in]")).toBeNull();
    expect(pane.querySelector("header .status")!.textContent).toContain("Claude · Ready");
    expect(pane.querySelector("footer .hint")!.textContent).not.toBe(T.notice.claude_signed_out); // signed in: the line has done its job
    expect(w.boxOf("c").value).toBe("my question");
    await key(w.boxOf("c"), { key: "Enter" });
    expect(sends(w.hub)).toHaveLength(2);
  });

  describe("S37: after an app update only the Claude program is missing", () => {
    async function missing() {
      const w = await restart([claude("c", 1, "Claude chat")]);
      await w.hub.resolve("claude_status", undefined, "not_downloaded");
      await open(w, "c", "Claude chat");
      await send(w.boxOf("c"), "my question");
      await w.hub.reject("chat_send", "c", "claude_not_ready");
      const pane = w.pane("c")!;
      const card = () => pane.querySelector<HTMLElement>('[data-sign-in="update"]');
      const button = () => card()!.querySelector<HTMLButtonElement>("button")!;
      return { ...w, pane, card, button };
    }

    test("a download card in the sign-in card's place; the message is back in the box", async () => {
      const w = await missing();
      expect(w.card()!.querySelector("h2")!.textContent).toBe("Download Claude");
      expect(w.card()!.querySelector("p")!.textContent).toBe("This version of Thoth needs a newer Claude, about 160\u00a0MB."); // the size stays on one line
      expect(w.button().textContent).toBe("Download Claude");
      expect(w.card()!.textContent).not.toMatch(/sign|browser/i);
      expect(w.pane.querySelector("header .status")!.textContent).toBe("Claude · Update needed");
      expect(w.boxOf("c").value).toBe("my question");
      expect(w.boxOf("c").disabled).toBe(true);
      expect(w.hub.count("claude_download")).toBe(0); // only on a click
    });

    test("while it downloads: same words, the button can't be pressed again, Hide beside it; no browser", async () => {
      const w = await missing();
      await click(w.button());
      expect(w.button().textContent).toBe("Downloading Claude…");
      expect(w.button().getAttribute("aria-disabled")).toBe("true");
      await click(w.button());
      expect(w.hub.count("claude_download")).toBe(1);
      expect([...w.card()!.querySelectorAll("button")].map((b) => b.textContent)).toEqual(["Downloading Claude…", "Hide"]);
      expect(w.card()!.querySelector("h2")!.textContent).toBe("Download Claude");
      expect(w.card()!.textContent).not.toMatch(/browser/i);
    });

    test.each(["ready", "signed_out"])("Hide closes the card at once, and it stays closed when the download ends (%s)", async (end) => {
      const w = await missing();
      await click(w.button());
      await click(w.card()!.querySelector(".act.quiet"));
      expect(w.pane.querySelector("[data-sign-in]")).toBeNull();
      expect(w.boxOf("c").value).toBe("my question");
      expect(w.boxOf("c").disabled).toBe(false);
      await w.hub.resolve("claude_download", undefined, end);
      expect(w.pane.querySelector("[data-sign-in]")).toBeNull();
      expect(w.hub.count("claude_sign_in")).toBe(0);
    });

    test.each([
      ["Rust says it failed", (w: { hub: Hub }) => w.hub.resolve("claude_download", undefined, "failed")],
      ["the call fails", (w: { hub: Hub }) => w.hub.reject("claude_download", undefined, "internal")],
    ])("a download that fails after Hide (%s): the next send offers it again, not the sign-in", async (_, fail) => {
      const w = await missing();
      await click(w.button());
      await click(w.card()!.querySelector(".act.quiet"));
      await fail(w);
      expect(w.pane.querySelector("[data-sign-in]")).toBeNull();
      await key(w.boxOf("c"), { key: "Enter" });
      await w.hub.reject("chat_send", "c", "claude_not_ready");
      expect(w.button().textContent).toBe("Download Claude");
    });

    test("sent again after Hide, while it still downloads: the card is back, and signed out ends on the sign-in card", async () => {
      const w = await missing();
      await click(w.button());
      await click(w.card()!.querySelector(".act.quiet"));
      await key(w.boxOf("c"), { key: "Enter" });
      await w.hub.reject("chat_send", "c", "claude_not_ready");
      expect(w.button().textContent).toBe("Downloading Claude…");
      await w.hub.resolve("claude_download", undefined, "signed_out");
      expect(w.pane.querySelector("[data-sign-in] h2")!.textContent).toBe(T.claude.signIn.title);
      expect(w.hub.count("claude_download")).toBe(1);
    });

    test("downloaded and still signed in: the card closes and the message sends", async () => {
      const w = await missing();
      await click(w.button());
      await w.hub.resolve("claude_download", undefined, "ready");
      expect(w.pane.querySelector("[data-sign-in]")).toBeNull();
      expect(w.hub.count("claude_sign_in")).toBe(0);
      expect(w.boxOf("c").value).toBe("my question");
      await key(w.boxOf("c"), { key: "Enter" });
      expect(sends(w.hub)).toHaveLength(2);
    });

    test("downloaded but signed out: today's sign-in card, and the browser only on its button", async () => {
      const w = await missing();
      await click(w.button());
      await w.hub.resolve("claude_download", undefined, "signed_out");
      expect(w.card()).toBeNull();
      expect(w.pane.querySelector("[data-sign-in] h2")!.textContent).toBe(T.claude.signIn.title);
      expect(w.pane.textContent).not.toContain("Couldn’t download"); // also what Rust answers when only the sign-in check failed
      expect(w.hub.count("claude_sign_in")).toBe(0);
      expect(w.boxOf("c").value).toBe("my question");
    });

    test.each([
      ["Rust says it failed", (w: { hub: Hub }) => w.hub.resolve("claude_download", undefined, "failed")],
      ["the call fails", (w: { hub: Hub }) => w.hub.reject("claude_download", undefined, "internal")],
    ])("a failed download (%s): said so, and the same button tries again", async (_, fail) => {
      const w = await missing();
      const buttons = () => [...w.card()!.querySelectorAll("button")].map((b) => b.textContent);
      expect(buttons()).toEqual(["Download Claude"]); // nothing to hide yet
      await click(w.button());
      await fail(w);
      expect(buttons()).toEqual(["Download Claude"]);
      expect(w.card()!.querySelector(".sign-err")!.textContent).toBe("Couldn’t download Claude.");
      expect(w.button().textContent).toBe("Download Claude");
      await click(w.button());
      expect(w.hub.count("claude_download")).toBe(2);
    });

    test("the header says Update needed before the first send and after Hide, Ready once it is there; a Codex chat is left alone", async () => {
      const w = await restart([claude("c", 1, "Claude chat"), row("a", 2, "Codex chat")]);
      await w.hub.resolve("claude_status", undefined, "not_downloaded");
      await open(w, "c", "Claude chat");
      const status = (chat: string) => w.pane(chat)!.querySelector("header .status")!.textContent;
      const phase = () => w.pane("c")!.querySelector("header .status")!.getAttribute("data-phase");
      expect(status("c")).toBe("Claude · Update needed");
      expect(phase()).toBe("update"); // in sight: app.css hides a "ready" header
      await send(w.boxOf("c"), "my question");
      await w.hub.reject("chat_send", "c", "claude_not_ready");
      await click(w.pane("c")!.querySelector('[data-sign-in="update"] button'));
      await click(w.pane("c")!.querySelector('[data-sign-in="update"] .act.quiet'));
      expect(status("c")).toBe("Claude · Update needed");
      expect(phase()).toBe("update");
      await click(w.rowOf("Codex chat")); // opened while Claude is still missing
      await w.hub.resolve("chat_open", "a", { chat: "a", loaded: false, turns: [], lastTurn: 0 });
      expect(status("a")).toBe("Codex · Ready");
      await w.hub.resolve("claude_download", undefined, "ready");
      expect(status("c")).toBe("Claude · Ready");
      expect(phase()).toBe("ready");
    });

    test("a status check that did not answer (failed) leaves the header quiet, before and after Claude answers", async () => {
      const w = await restart([claude("c", 1, "Claude chat")]);
      await w.hub.resolve("claude_status", undefined, "failed");
      await open(w, "c", "Claude chat");
      const status = () => w.pane("c")!.querySelector("header .status")!.textContent;
      expect(status()).toBe("Claude · Ready");
      await send(w.boxOf("c"), "my question");
      await w.hub.resolve("chat_send", "c", "claude says");
      expect(w.pane("c")!.textContent).toContain("claude says");
      expect(status()).toBe("Claude · Ready");
    });

    test("sent from a second chat while it downloads: its card says so too, one download, and both close when it ends", async () => {
      const w = await restart([claude("c", 1, "Claude chat"), claude("d", 2, "Other chat")]);
      await w.hub.resolve("claude_status", undefined, "not_downloaded");
      const button = (chat: string) => w.pane(chat)!.querySelector<HTMLButtonElement>('[data-sign-in="update"] button');
      await open(w, "c", "Claude chat");
      await send(w.boxOf("c"), "one");
      await w.hub.reject("chat_send", "c", "claude_not_ready");
      await click(button("c"));
      await open(w, "d", "Other chat");
      await send(w.boxOf("d"), "two");
      await w.hub.reject("chat_send", "d", "claude_not_ready");
      expect(button("d")!.textContent).toBe("Downloading Claude…");
      await click(button("d"));
      expect(w.hub.count("claude_download")).toBe(1);
      await w.hub.resolve("claude_download", undefined, "ready");
      expect([button("c"), button("d")]).toEqual([null, null]);
      expect([w.boxOf("c").value, w.boxOf("d").value]).toEqual(["one", "two"]);
    });

    test("a download that failed in one chat: another saved chat gets the download card, not the sign-in", async () => {
      const w = await restart([claude("c", 1, "Claude chat"), claude("d", 2, "Other chat")]);
      await w.hub.resolve("claude_status", undefined, "not_downloaded");
      await open(w, "c", "Claude chat");
      await send(w.boxOf("c"), "one");
      await w.hub.reject("chat_send", "c", "claude_not_ready");
      await click(w.pane("c")!.querySelector('[data-sign-in="update"] button'));
      await w.hub.resolve("claude_download", undefined, "failed");
      await open(w, "d", "Other chat");
      await send(w.boxOf("d"), "two");
      await w.hub.reject("chat_send", "d", "claude_not_ready");
      expect(w.pane("d")!.querySelector('[data-sign-in="update"] button')!.textContent).toBe("Download Claude");
    });

    test.each([
      ["ready", null],
      ["signed_out", T.claude.signIn.title],
    ])("sent before Claude's state is known: the download card, until it turns out %s", async (status, title) => {
      const w = await restart([claude("c", 1, "Claude chat")]);
      await open(w, "c", "Claude chat");
      await send(w.boxOf("c"), "my question");
      await w.hub.reject("chat_send", "c", "claude_not_ready");
      const pane = w.pane("c")!;
      expect(pane.querySelector('[data-sign-in="update"]')).not.toBeNull();
      await w.hub.resolve("claude_status", undefined, status);
      expect(pane.querySelector('[data-sign-in="update"]')).toBeNull();
      expect(pane.querySelector("[data-sign-in] h2")?.textContent ?? null).toBe(title);
      expect(w.hub.count("claude_sign_in")).toBe(0);
    });

    test("the server said signed out: today's sign-in card, not the download card", async () => {
      const w = await restart([claude("c", 1, "Claude chat")]);
      await w.hub.resolve("claude_status", undefined, "not_downloaded");
      await open(w, "c", "Claude chat");
      await send(w.boxOf("c"), "my question");
      await w.hub.reject("chat_send", "c", "claude_signed_out");
      expect(w.pane("c")!.querySelector("[data-sign-in] h2")!.textContent).toBe(T.claude.signIn.title);
    });
  });

  test("Cancel while the sign-in is still getting Claude ready opens no browser; the message stays", async () => {
    const w = await sent();
    await w.hub.reject("chat_send", "c", "claude_not_ready");
    const pane = w.pane("c")!;
    await click(pane.querySelector("[data-sign-in] .act"));
    await click(pane.querySelector("[data-sign-in] .act.quiet"));
    await w.hub.resolve("claude_download", undefined, "signed_out");
    expect(w.hub.count("claude_sign_in")).toBe(0);
    expect(pane.querySelector("[data-sign-in]")).toBeNull();
    expect(w.boxOf("c").value).toBe("my question");
    expect(w.boxOf("c").disabled).toBe(false);
  });

  test("a chat with its sign-in card up is not let go, and keeps the message while you are elsewhere", async () => {
    const w = await restart([claude("c", 1, "Claude chat"), row("a", 2, "A")]);
    await open(w, "c", "Claude chat");
    await send(w.boxOf("c"), "keep");
    await click(w.rowOf("A"));
    await w.hub.resolve("chat_open", "a");
    await w.hub.reject("chat_send", "c", "claude_not_ready");
    expect(released(w.hub, "c")).toBe(0);
    await click(w.rowOf("Claude chat"));
    expect(w.boxOf("c").value).toBe("keep");
    expect(w.pane("c")!.querySelector("[data-sign-in]")).not.toBeNull();
    expect(w.pane("a")!.querySelector("[data-sign-in]")).toBeNull();
  });
});

describe("S17: a new chat in a folder takes Claude", () => {
  const DIR = "/Users/x/Projects/demo-app";
  /** A new folder chat (Codex), its model picker open on Claude's models */
  async function folderChat() {
    const hub = fakeHub();
    const host = await mountShell(hub, MAX_PANES, true);
    const d = dom(host);
    await hub.resolve("chat_list", undefined, { chats: [], next: null });
    await hub.resolve("chat_new", undefined, { chat: "f1", folder: DIR });
    await hub.resolve("chat_folders", undefined, NO_FOLDERS);
    await click(host.querySelector(".pick-in[aria-haspopup=menu]"));
    await hub.resolve("claude_status", undefined, "ready");
    await click(host.querySelector('[role="tab"][data-provider="claude"]'));
    return { hub, host, ...d };
  }
  const haiku = (host: Element) => [...host.querySelectorAll('[role="menuitemradio"]')].find((i) => i.textContent?.includes("Haiku")) ?? null;

  test("Claude is not locked by the folder; the new Claude chat keeps the folder, replaces the empty chat and says what Claude does there", async () => {
    const { hub, host } = await folderChat();
    expect(host.querySelector(".eng-note")).toBeNull(); // no "Choose No folder" line
    await click(haiku(host));
    expect(hub.calls.filter(([c]) => c === "chat_new").at(-1)).toEqual(["chat_new", { engine: "claude", model: "claude-haiku-5-5", folder: DIR, replace: "f1" }]);
    await hub.resolve("chat_new", undefined, { chat: "claude-1", folder: DIR });
    expect(host.querySelector(".folder-row .name")?.textContent).toBe("demo-app");
    expect(released(hub, "f1")).toBe(1);
    // S21: Claude runs commands in every build, so the first frame already has copy A (nothing is asked of the engine)
    expect(hub.calls.filter(([c]) => c === "claude_commands")).toHaveLength(0);
    expect(host.querySelector(".blank h2")?.textContent).toBe(T.claude.emptyTitle);
    expect(host.querySelector(".blank")?.textContent).toContain(T.folder.emptyFolderClaude("demo-app"));
    expect(host.querySelector(".blank")?.textContent).toContain(T.emptySaved);
  });

  test("S21: the empty folder chat says copy A, word for word", async () => {
    const { hub, host } = await folderChat();
    await click(haiku(host));
    await hub.resolve("chat_new", undefined, { chat: "claude-1", folder: DIR });
    expect(host.querySelector(".blank")?.textContent).toContain(T.folder.emptyFolderClaude("demo-app"));
    expect(host.querySelector(".blank")?.textContent).not.toContain("asks before every write");
    expect(T.folder.emptyFolderClaude("demo-app")).toBe("Claude reads and edits files and runs commands in demo-app without asking. Commands can change or delete files there and have no network. Claude asks first before it changes files that other tools run, like AGENTS.md, and can’t use files outside the folder.");
  });

  test("a folder Codex holds: the refusal is said under the chip, the chat stays as it was", async () => {
    const { hub, host } = await folderChat();
    await click(haiku(host));
    await hub.reject("chat_new", undefined, "folder_in_use");
    expect(host.querySelector(".folder-err")?.textContent).toBe(`demo-app (${DIR.replace("/Users/x", "~")}). ${T.folder.inUse("Codex")} ${T.folder.stays("Codex")}`); // the same folder: no "still uses demo-app" twice
    expect(host.querySelector(".folder-row .name")?.textContent).toBe("demo-app");
    expect(released(hub, "f1")).toBe(0);
  });
});
