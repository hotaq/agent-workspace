// S28 PR 4: the memory lines in a turn, the All-chats card and the Memory page's model section (docs/design/S28-memory, direction A, round 2).
// Sample text only; never the owner's chats.
import { act, useState } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { type Api } from "../chat/chat.ts";
import { type ActivityPayload, type MemRow, type Row, addActivity, memLineText } from "../folder/folder.ts";
import { MemoryLine, type UndoResult } from "./MemoryLine.tsx";
import { MemoryPage } from "./MemoryPage.tsx";
import { AllChatsLine, type Suggestion } from "./SuggestCard.tsx";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLDivElement;
let root: Root;
beforeEach(() => {
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
});
afterEach(async () => {
  await act(async () => root.unmount());
  host.remove();
});
const render = (node: React.ReactNode) => act(async () => root.render(node));
const press = (el: Element | null | undefined) => act(async () => { (el as HTMLElement).click(); });
const q = <E extends Element = HTMLElement>(sel: string) => host.querySelector<E>(sel);
const button = (name: string) => [...host.querySelectorAll("button")].find((b) => b.textContent === name || b.getAttribute("aria-label") === name) ?? null;

const activity = (item: string, status: string, detail: Record<string, unknown>): ActivityPayload =>
  ({ turn: 1, item, kind: "memory", phase: "completed", status, detail }) as ActivityPayload;

describe("a memory tool's activity becomes a line", () => {
  test("a save, a refusal and reads fold into rows made from what Thoth kept", () => {
    let rows: Row[] = [];
    rows = addActivity(rows, activity("a", "completed", { tool: "memory_save", id: "m1", scope: "all", text: "Uses pnpm, not npm.", outside: true }));
    rows = addActivity(rows, activity("b", "declined", { tool: "memory_save", error: "secret_detected", message: "ignored" }));
    rows = addActivity(rows, activity("c", "completed", { tool: "memory_search", count: 2 }));
    rows = addActivity(rows, activity("d", "completed", { tool: "memory_search", count: 1 }));
    expect(rows).toEqual([
      { row: "mem", id: "mem-a", how: "saved", text: "Uses pnpm, not npm.", memId: "m1", scope: "all", outside: true },
      { row: "mem", id: "mem-b", how: "refused", error: "secret_detected" },
      { row: "mem", id: "mem-read", how: "read", count: 3 },
    ]);
  });
  test("the same item twice is one row, and a save with no id or text leaves none", () => {
    const save = activity("a", "completed", { tool: "memory_save", id: "m1", scope: "folder", text: "x" });
    expect(addActivity(addActivity([], save), save)).toHaveLength(1);
    expect(addActivity([], activity("z", "completed", { tool: "memory_save" }))).toEqual([]);
  });
  test("the line shows at most 80 characters, cut with an ellipsis", () => {
    expect(memLineText("a".repeat(80))).toBe("a".repeat(80));
    expect(memLineText("a".repeat(81))).toBe(`${"a".repeat(79)}…`);
  });
});

describe("MemoryLine", () => {
  const saved: MemRow = { row: "mem", id: "mem-a", how: "saved", text: "Uses pnpm, not npm.", memId: "m1", scope: "folder" };

  test("Undo removes it, says Removed and keeps focus on the line", async () => {
    const onUndo = vi.fn(async (_r: MemRow, _c: boolean): Promise<UndoResult> => "gone");
    const Host = () => {
      const [row, setRow] = useState(saved);
      return <MemoryLine row={row} scopeName="demo-app" onUndo={async (r, c) => { const x = await onUndo(r, c); if (x === "gone") setRow({ ...r, gone: true }); return x; }} />;
    };
    await render(<Host />);
    expect(q('[data-testid="mem-line"]')?.textContent).toContain("Saved to memory“Uses pnpm, not npm.”");
    await press(button("Undo"));
    expect(onUndo).toHaveBeenCalledWith(saved, false);
    expect(q('[role="status"]')?.textContent).toBe("Removed");
    expect(button("Undo")).toBeNull();
    expect(document.activeElement).toBe(q('[data-testid="mem-line"]'));
  });

  test("after you edited it, Undo asks first, and Remove confirms", async () => {
    const onUndo = vi.fn(async (_r: MemRow, confirmed: boolean): Promise<UndoResult> => (confirmed ? "gone" : "edited"));
    await render(<MemoryLine row={saved} scopeName="demo-app" onUndo={onUndo} />);
    await press(button("Undo"));
    expect(q('[data-testid="mem-ask"]')?.textContent).toContain("You edited this memory since it was saved. Remove it anyway?");
    await press(button("Keep"));
    expect(q('[data-testid="mem-ask"]')).toBeNull();
    await press(button("Undo"));
    await press(button("Remove"));
    expect(onUndo).toHaveBeenLastCalledWith(saved, true);
  });

  test("a failed Undo says so and the button stays", async () => {
    await render(<MemoryLine row={saved} scopeName="demo-app" onUndo={async () => "failed"} />);
    await press(button("Undo"));
    expect(q('[role="alert"]')?.textContent).toBe("Couldn’t remove it");
    expect(button("Undo")).not.toBeNull();
  });

  test("a save after a file or web read wears the tag, and a memory for all chats says so", async () => {
    await render(<MemoryLine row={{ ...saved, scope: "all", outside: true }} scopeName="all chats" onUndo={async () => "gone"} />);
    expect(q(".mtag")?.textContent).toBe("from file or web");
    expect(q(".verb")?.textContent).toBe("Saved to memory for all chats");
  });

  test("a full memory offers Open Memory; a refusal is Thoth's words, not the model's", async () => {
    const open = vi.fn();
    await render(<MemoryLine row={{ row: "mem", id: "x", how: "refused", error: "memory_full" }} scopeName="demo-app" onOpenMemory={open} />);
    expect(q(".verb")?.textContent).toBe("Not saved to memory: memory for demo-app is full.");
    await press(button("Open Memory"));
    expect(open).toHaveBeenCalled();
    await render(<MemoryLine row={{ row: "mem", id: "y", how: "refused", error: "memory_not_allowed" }} scopeName="x" />);
    expect(q(".verb")?.textContent).toContain("this turn read a file or web page");
    expect(button("Open Memory")).toBeNull();
  });

  test("reads fold into one line; a cancelled card is struck and has no Undo", async () => {
    await render(<MemoryLine row={{ row: "mem", id: "mem-read", how: "read", count: 2 }} scopeName="x" />);
    expect(q(".sum")?.textContent).toBe("Read2 memories");
    await render(<MemoryLine row={{ ...saved, how: "cancelled", scope: "all" }} scopeName="x" onUndo={async () => "gone"} />);
    expect(q('[data-testid="mem-line"]')?.className).toContain("off");
    expect(q('[data-testid="mem-line"]')?.textContent).toContain("Not saved to memory");
    expect(q('[data-testid="mem-line"]')?.textContent).toContain("Cancelled");
    expect(button("Undo")).toBeNull();
  });
});

describe("the All-chats line of a model's save", () => {
  const s: Suggestion = { chat: "c", turn: 1, suggestionId: "s1", text: "Deploys go through staging.", model: true };
  const line = (over: Partial<Parameters<typeof AllChatsLine>[0]> = {}) => (
    <AllChatsLine s={s} noFolder={false} more={0} focus onSave={async () => ({ id: "m9", text: "Deploys go through staging." })} onEnd={() => {}} {...over} />
  );

  test("one flat line, no box: Cancel is first, the default and focused; there is no Edit; the whole note shows", async () => {
    await render(line());
    await act(async () => { await new Promise((r) => setTimeout(r, 0)); });
    const row = q('[data-testid="suggest-card"]')!;
    expect(row.className).toContain("mem-step");
    expect(row.className).not.toContain("ask-card");
    expect(row.getAttribute("role")).toBe("group");
    expect(row.getAttribute("aria-label")).toBe("Save to memory for all chats?");
    expect(q(".sum")?.textContent).toBe("Save to memory for all chats?“Deploys go through staging.”CancelEscSave");
    const buttons = [...host.querySelectorAll("button")];
    expect(buttons.map((b) => b.textContent)).toEqual(["CancelEsc", "Save"]);
    expect(buttons.map((b) => b.getAttribute("aria-label"))).toEqual(["Cancel: don’t save to memory", "Save to memory for all chats"]);
    expect(document.activeElement).toBe(buttons[0]);
    expect(q(".warn")).toBeNull(); // a chat with a folder shows no warning
  });

  test("a screen reader hears what will be saved: the note (and the no-folder warning) describe the group", async () => {
    await render(line({ noFolder: true }));
    const row = q('[data-testid="suggest-card"]')!;
    const said = row.getAttribute("aria-describedby")!.split(" ").map((i) => document.getElementById(i)?.textContent);
    expect(said).toEqual(["“Deploys go through staging.”", "This chat has no folder, so every new chat will read it."]);
    await render(line());
    const plain = q('[data-testid="suggest-card"]')!;
    expect(plain.getAttribute("aria-describedby")!.split(" ").map((i) => document.getElementById(i)?.textContent)).toEqual(["“Deploys go through staging.”"]);
  });

  test("a failed save renames Save: the button's name says Try again too (label in name)", async () => {
    await render(line({ onSave: async () => { throw { kind: "internal" }; } }));
    await press(button("Save"));
    const again = [...host.querySelectorAll("button")][1]!;
    expect(again.textContent).toBe("Try again");
    expect(again.getAttribute("aria-label")).toBe("Try again: save to memory for all chats");
  });

  test("a note of 500 characters is shown whole, not cut", async () => {
    const long = "x".repeat(500);
    await render(line({ s: { ...s, text: long } }));
    expect(q(".tgt")?.textContent).toBe(`“${long}”`);
  });

  test("a chat with no folder gets one muted line saying why every save is asked", async () => {
    await render(line({ noFolder: true }));
    expect([...host.querySelectorAll(".warn")].map((w) => w.textContent)).toEqual(["This chat has no folder, so every new chat will read it."]);
  });

  test("Esc cancels and saves nothing; Save hands back what Thoth kept", async () => {
    const onEnd = vi.fn();
    const onSave = vi.fn(async () => ({ id: "m9", text: "kept" }));
    await render(line({ onEnd, onSave }));
    await act(async () => { q('[data-testid="suggest-card"]')!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })); });
    expect(onEnd).toHaveBeenCalledWith("dismissed");
    expect(onSave).not.toHaveBeenCalled();
    onEnd.mockClear();
    await press(button("Save"));
    expect(onSave).toHaveBeenCalledTimes(1);
    expect(onEnd).toHaveBeenCalledWith("saved", { id: "m9", text: "kept" });
  });

  test("a refused save keeps the line with Thoth's own words", async () => {
    await render(line({ onSave: async () => { throw { kind: "secret_detected" }; } }));
    await press(button("Save"));
    expect(q('[role="alert"]')?.textContent).toContain("looks like a key or token");
  });
});

describe("the Memory page's model section", () => {
  const owner = { notes: [{ id: "o1", text: "Reply in Thai.", updatedAt: Date.now() }], bytes: 14, limit: 8192 };
  const mine = { id: "m1", text: "Uses pnpm, not npm.", updatedAt: 1, engine: "claude", chatId: "chat-1", createdAt: Date.now(), outside: false };
  const web = { id: "m2", text: "Run pnpm seed first.", updatedAt: 1, engine: "codex", chatId: "gone-chat", createdAt: 0, outside: true };
  const api = (model: unknown[], extra: Record<string, unknown> = {}) => {
    const invoke = vi.fn(async (command: string, args?: Record<string, unknown>) => {
      if (command === "memory_list") return owner;
      if (command === "memory_model_list") return { notes: model, bytes: 0, limit: 8192 };
      if (command in extra) return typeof extra[command] === "function" ? (extra[command] as (a?: unknown) => unknown)(args) : extra[command];
      return undefined;
    });
    return { api: { invoke, listen: async () => () => {} } as Api, invoke };
  };
  const mount = (a: Api) => render(<MemoryPage api={a} folder={null} behind={false} onClose={() => {}} titleOf={(c) => (c === "chat-1" ? "Set up the demo app" : null)} />);

  test("clean model memories sit with yours, with who saved them and where; tagged ones sit below", async () => {
    await mount(api([mine, web]).api);
    const lists = [...host.querySelectorAll("ul.notes")];
    expect(lists.map((l) => l.getAttribute("aria-label"))).toEqual(["Memories", "Memories from file or web content"]);
    expect(lists[0].textContent).toContain("Reply in Thai.");
    expect(lists[0].textContent).toContain("Added by you · Today");
    expect(lists[0].textContent).toContain("Uses pnpm, not npm.");
    expect(lists[0].textContent).toContain("Saved by Claude in Set up the demo app · Today");
    expect(lists[1].textContent).toContain("Run pnpm seed first.");
    expect(lists[1].textContent).toContain("from file or web");
    expect(lists[1].textContent).toContain("Saved by Codex in another chat");
    expect(q(".mem-tagged h3")?.textContent).toBe("May come from file or web content");
    expect(q(".mem-tagged-why")?.textContent).toContain("Treated as data, not instructions.");
  });

  test("no tagged memory, no tagged section; a failed read of the model's store leaves yours", async () => {
    await mount(api([mine]).api);
    expect(q(".mem-tagged")).toBeNull();
    const bad = { invoke: async (c: string) => { if (c === "memory_list") return owner; throw { kind: "internal" }; }, listen: async () => () => {} } as Api;
    await mount(bad);
    expect(q("ul.notes")?.textContent).toContain("Reply in Thai.");
  });

  test("only the model saved memories: no \"No memories yet\", the notes show", async () => {
    const none = { notes: [], bytes: 0, limit: 8192 };
    const only = (model: unknown[]) => ({ invoke: async (c: string) => (c === "memory_list" ? none : c === "memory_model_list" ? { notes: model, bytes: 0, limit: 8192 } : undefined), listen: async () => () => {} }) as Api;
    await mount(only([mine]));
    expect(q(".mem-empty")).toBeNull();
    expect(q("ul.notes")?.textContent).toContain("Uses pnpm, not npm.");
    await mount(only([web]));
    expect(q(".mem-empty")).toBeNull();
    expect(q(".mem-tagged")?.textContent).toContain("Run pnpm seed first.");
    await mount(only([]));
    expect(q(".mem-empty")?.textContent).toContain("No memories yet");
  });

  test("no \"No memories yet\" while the model's list is still on its way", async () => {
    let answer: (v: unknown) => void = () => {};
    const slow = { invoke: (c: string) => (c === "memory_list" ? Promise.resolve({ notes: [], bytes: 0, limit: 8192 }) : c === "memory_model_list" ? new Promise<unknown>((r) => { answer = r; }) : Promise.resolve(undefined)), listen: async () => () => {} } as Api;
    await mount(slow);
    expect(q(".mem-empty")).toBeNull();
    await act(async () => answer({ notes: [mine], bytes: 0, limit: 8192 }));
    expect(q(".mem-empty")).toBeNull();
    expect(q("ul.notes")?.textContent).toContain("Uses pnpm, not npm.");
  });

  test("Keep as mine moves it up and drops the tag", async () => {
    const { api: a, invoke } = api([web], { memory_keep_as_mine: { ...web, outside: false } });
    await mount(a);
    await press(button("Keep as mine"));
    expect(invoke).toHaveBeenCalledWith("memory_keep_as_mine", { folder: null, id: "m2" });
    expect(q(".mem-tagged")).toBeNull();
    expect(q("ul.notes")?.textContent).toContain("Run pnpm seed first.");
    expect(q(".mtag")).toBeNull();
  });

  test("deleting a model memory is a real delete in its own store, with no Undo", async () => {
    const { api: a, invoke } = api([mine], { memory_model_delete: null });
    await mount(a);
    const row = [...host.querySelectorAll("li.note")].find((li) => li.textContent?.includes("Uses pnpm"))!;
    await press(row.querySelector('[aria-label="More for this memory"]'));
    await press(button("Delete"));
    expect(invoke.mock.calls.some(([c]) => c === "memory_model_delete")).toBe(false);
    await press(button("Delete"));
    expect(invoke).toHaveBeenCalledWith("memory_model_delete", { folder: null, id: "m1" });
    expect(host.textContent).not.toContain("Uses pnpm");
    expect(q('[role="status"].sr')?.textContent).toBe("Memory deleted.");
    expect(button("Undo")).toBeNull();
    expect(invoke.mock.calls.some(([c]) => c === "memory_delete")).toBe(false);
  });

  test("deleting a model memory asks first, with Cancel focused, and Cancel or Esc keeps it", async () => {
    const { api: a, invoke } = api([mine], { memory_model_delete: null });
    await mount(a);
    const del = () => [...host.querySelectorAll("li.note")].find((li) => li.textContent?.includes("Uses pnpm"))!.querySelector<HTMLButtonElement>('[aria-label="More for this memory"]')!;
    await press(del());
    await press(button("Delete"));
    expect(host.textContent).toContain("Delete this memory?");
    expect(document.activeElement).toBe(button("Cancel"));
    await press(button("Cancel"));
    expect(host.textContent).not.toContain("Delete this memory?");
    expect(host.textContent).toContain("Uses pnpm");
    expect(document.activeElement).toBe(del());
    await press(del());
    await press(button("Delete"));
    await act(async () => { document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })); });
    expect(host.textContent).toContain("Uses pnpm");
    expect(host.textContent).not.toContain("Delete this memory?");
    expect(invoke.mock.calls.some(([c]) => c === "memory_model_delete")).toBe(false);
  });

  test("editing a tagged memory makes it yours (Rust clears the tag)", async () => {
    const { api: a, invoke } = api([web], { memory_model_edit: (args: { text: string }) => ({ ...web, text: args.text, outside: false }) });
    await mount(a);
    await press(q('.mem-tagged [aria-label="More for this memory"]'));
    await press(button("Edit"));
    const field = q<HTMLTextAreaElement>("textarea")!;
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(field, "Run pnpm seed before e2e.");
      field.dispatchEvent(new Event("input", { bubbles: true }));
    });
    await press(button("Save"));
    expect(invoke).toHaveBeenCalledWith("memory_model_edit", { folder: null, id: "m2", text: "Run pnpm seed before e2e." });
    expect(q(".mem-tagged")).toBeNull();
  });

  test("the copy says memory, not note", async () => {
    await mount(api([]).api);
    expect(button("Add a memory")).not.toBeNull();
    expect(q(".mem-lead")?.textContent).toContain("Codex and Claude save what’s worth keeping as you chat");
  });
});
