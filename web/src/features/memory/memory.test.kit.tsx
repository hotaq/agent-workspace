// The Memory page alone over a fake Rust, shared by its test files. ".test." in its name: test code, which the source
// checks skip; not "*.test.tsx", so it is not run as a test file. Sample text only; never the owner's chats.
import { act, type ComponentProps } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, vi } from "vitest";
import type { Api } from "../chat/chat.ts";
import type { Bot } from "../bots/listing.ts";
import { MemoryPage } from "./MemoryPage.tsx";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

export type Args = { folder?: string | null; bot?: string; id?: string; text?: string; pinned?: boolean; at?: number };
export type Saved = { id: string; text: string; updatedAt: number; engine?: string; chatId?: string; createdAt?: number; outside?: boolean; pinned?: boolean };
/** What Rust holds: notes by scope ("all", "bot:<id>", "folder:<path>"), and answers a test gives itself */
export type Fake = {
  own?: Record<string, Saved[]>;
  model?: Record<string, Saved[]>;
  folders?: { folders?: string[]; unreadable?: number; hidden?: number; failed?: string[] };
  on?: Record<string, (args: Args) => unknown>;
};

export const note = (id: string, text: string, over: Partial<Saved> = {}): Saved => ({ id, text, updatedAt: Date.now(), ...over });
export const byBot = (id: string, text: string, over: Partial<Saved> = {}): Saved =>
  note(id, text, { engine: "codex", chatId: "c1", createdAt: Date.now(), outside: false, ...over });
export const bot = (id: string, name: string): Bot => ({ id, name, role: "General", color: 1 });
export const scopeOf = (a: Args) => a.bot ? `bot:${a.bot}` : a.folder ? `folder:${a.folder}` : "all";

function fakeRust(fake: Fake) {
  const invoke = vi.fn(async (command: string, args: Args = {}): Promise<unknown> => {
    const answer = fake.on?.[command];
    if (answer) return answer(args);
    const key = scopeOf(args);
    const found = () => [...(fake.own?.[key] ?? []), ...(fake.model?.[key] ?? [])].find((n) => n.id === args.id)!;
    if (command === "memory_list") return { notes: fake.own?.[key] ?? [], bytes: 0, limit: 8192 };
    if (command === "memory_model_list") return { notes: fake.model?.[key] ?? [], bytes: 0, limit: 8192 };
    if (command === "memory_folders") return { folders: [], unreadable: 0, hidden: 0, failed: [], ...fake.folders };
    if (command === "memory_add") return note("new", args.text!);
    if (command === "memory_edit" || command === "memory_model_edit") return { ...found(), text: args.text, outside: false };
    if (command === "memory_keep_as_mine") return { ...found(), outside: false };
    if (command === "memory_set_pinned") return { ...found(), pinned: args.pinned || undefined };
    if (command === "memory_restore") return note("back", args.text!);
    return null;
  });
  return { invoke, api: { invoke, listen: async () => () => {} } as unknown as Api };
}

type Props = Partial<Omit<ComponentProps<typeof MemoryPage>, "api" | "guard">>;

/** Call once per test file (or describe): the page is unmounted after each test */
export function useMemoryPage() {
  let host: HTMLDivElement;
  let root: Root;
  /** each mount is a fresh page */
  let mounts = 0;
  beforeEach(() => {
    host = document.createElement("div");
    document.body.appendChild(host);
    root = createRoot(host);
  });
  afterEach(async () => {
    await act(async () => root.unmount());
    host.remove();
  });

  const q = <E extends Element = HTMLElement>(sel: string) => host.querySelector<E>(sel);
  const all = <E extends Element = HTMLElement>(sel: string) => [...host.querySelectorAll<E>(sel)];
  /** A button by its words or its aria-label */
  const button = (name: string) => all<HTMLButtonElement>("button").find((b) => b.textContent === name || b.getAttribute("aria-label") === name) ?? null;
  const press = (el: Element | null | undefined) => act(async () => { (el as HTMLElement).click(); });
  const key = async (name: string, over: KeyboardEventInit = {}, target: Element = document.activeElement!) => {
    const event = new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true, ...over });
    await act(async () => { target.dispatchEvent(event); });
    return event;
  };
  const type = (value: string) => act(async () => {
    const field = q<HTMLTextAreaElement>("textarea")!;
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(field, value);
    field.dispatchEvent(new Event("input", { bubbles: true }));
  });
  const choose = (value: string) => act(async () => {
    const select = q<HTMLSelectElement>("select")!;
    Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, "value")!.set!.call(select, value);
    select.dispatchEvent(new Event("change", { bubbles: true }));
  });
  /** The list row holding this text (closed rows only) */
  const row = (text: string) => all<HTMLButtonElement>(".mem-row").find((b) => b.textContent!.includes(text))!;
  const group = (scope: string) => q(`[data-scope="${scope}"]`);
  const headings = () => all(".mem-group h3").map((h) => h.textContent);

  async function mount(fake: Fake = {}, props: Props = {}) {
    const rust = fakeRust(fake);
    const guard = { current: null as (() => Promise<boolean>) | null };
    const onClose = vi.fn();
    const reload = vi.fn(async () => {});
    const given = { folder: null, bots: [] as Bot[], behind: false, onClose, reload, ...props };
    const id = ++mounts;
    const rerender = (next: Props = {}) => act(async () => {
      root.render(<MemoryPage key={id} api={rust.api} guard={guard} {...Object.assign(given, next)} />);
    });
    await rerender();
    const calls = (command: string) => rust.invoke.mock.calls.filter(([c]) => c === command).map(([, a]) => a);
    return { ...rust, guard, onClose, reload, rerender, calls };
  }

  return { mount, host: () => host, q, all, button, press, key, type, choose, row, group, headings };
}
