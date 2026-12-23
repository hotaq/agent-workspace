// @vitest-environment happy-dom
import { act, useState } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { B } from "../../copy/bots.ts";
import { BotAvatar, roleMark } from "./BotAvatar.tsx";
import { BotHead, BotList, type BotRowData, BotsTop, ChatOwner } from "./BotsLook.tsx";
import { type BotDraft, NewBot, nextColour } from "./NewBot.tsx";

let root: Root;
let host: HTMLDivElement;
beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  host = document.body.appendChild(document.createElement("div"));
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.useRealTimers();
});
const render = (el: React.ReactNode) => act(() => root.render(el));
const $ = <E extends HTMLElement>(sel: string) => host.querySelector<E>(sel)!;
const $$ = (sel: string) => [...host.querySelectorAll<HTMLElement>(sel)];
const click = (el: HTMLElement) => act(() => el.click());
const key = (k: string, init: KeyboardEventInit = {}) => act(() => void document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true, ...init })));

const bot = (id: string, more: Partial<BotRowData> = {}): BotRowData => ({ id, name: id, role: "General", colour: 1, ...more });
const no = () => {};
const list = { current: null, tab: "all", onTab: no, onOpen: no, onPin: no, onRetry: no } as const;

test("a role picks the shape and the badge; a typed one shows its first letter", () => {
  expect(roleMark(" code ")).toEqual({ shape: "code", letter: null });
  expect(roleMark("General")).toEqual({ shape: "general", letter: null });
  expect(roleMark("")).toEqual({ shape: "general", letter: null });
  expect(roleMark("bugs")).toEqual({ shape: "general", letter: "B" });
  expect(roleMark("นักเขียน").letter).toBe("นั"); // a whole letter with its mark, not half of one
  expect(roleMark("constructor")).toEqual({ shape: "general", letter: "C" });
  render(<BotAvatar role="General" colour={8} />);
  expect($(".bot-av").getAttribute("aria-hidden")).toBe("true");
  expect($(".badge")).toBeNull();
});

test("the ⋯ menu pins; Esc closes it and focus goes back", () => {
  const onPin = vi.fn();
  render(<BotList {...list} bots={[bot("a"), bot("b")]} onPin={onPin} />);
  click($(".bot-more"));
  expect(document.activeElement?.textContent).toBe(B.pin);
  key("Escape");
  expect($("[role=menu]")).toBeNull();
  expect(document.activeElement).toBe($(".bot-more"));
  click($(".bot-more"));
  click($("[role=menuitem]"));
  expect(onPin).toHaveBeenCalledWith("a", true);
});

test("at the limit Pin to top is off and says why; a pin has no ⋯ but its menu opens from the keyboard", () => {
  const onPin = vi.fn();
  render(<BotList {...list} bots={[bot("a", { pinned: true }), bot("b", { pinned: true }), bot("c", { pinned: true }), bot("d")]} onPin={onPin} />);
  click($(".bot-more"));
  const item = $("[role=menuitem]");
  expect(item.getAttribute("aria-disabled")).toBe("true");
  expect(item.textContent).toContain("3 of 3 pinned. Unpin one first.");
  click(item);
  expect(onPin).not.toHaveBeenCalled();
  key("Escape");
  expect($(".bot-pins .bot-more")).toBeNull();
  $(".bot-tile").focus();
  key("F10", { shiftKey: true });
  expect($("[role=menuitem]").textContent).toBe(B.unpin);
  click($("[role=menuitem]"));
  expect(onPin).toHaveBeenCalledWith("a", false);
});

test("focus follows a bot that is pinned from the keyboard", () => {
  function App() {
    const [bots, setBots] = useState([bot("a"), bot("b")]);
    return <BotList {...list} bots={bots} onPin={(id, pinned) => setBots((all) => all.map((b) => (b.id === id ? { ...b, pinned } : b)))} />;
  }
  render(<App />);
  click($(".bot-more"));
  click($("[role=menuitem]"));
  expect((document.activeElement as HTMLElement).className).toBe("bot-tile");
  expect((document.activeElement as HTMLElement).dataset.bot).toBe("a");
});

test("a long press opens the menu and does not open the bot", () => {
  vi.useFakeTimers();
  const onOpen = vi.fn();
  render(<BotList {...list} bots={[bot("a"), bot("b")]} onOpen={onOpen} />);
  const row = $(".bot-row");
  act(() => {
    row.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, pointerType: "touch" }));
    vi.advanceTimersByTime(600);
  });
  act(() => void row.dispatchEvent(new PointerEvent("pointerup", { bubbles: true, pointerType: "touch" })));
  click(row);
  expect($("[role=menu]")).not.toBeNull();
  expect(onOpen).not.toHaveBeenCalled();
});

test("Unread counts bots, lists them flat, and says so when there are none", () => {
  const bots = [bot("a", { pinned: true, unread: 5 }), bot("b", { unread: 1 }), bot("c")];
  render(<BotList {...list} tab="unread" bots={bots} />);
  expect($(".bot-tabs .bot-count").textContent).toBe("2");
  expect($(".bot-pins")).toBeNull();
  expect($$(".bot-row").map((r) => r.dataset.bot)).toEqual(["a", "b"]);
  expect($(".bot-row").textContent).toContain("5 unread replies");
  render(<BotList {...list} tab="unread" bots={[bot("a"), bot("b")]} />);
  expect(host.textContent).toContain(B.noneUnread.title);
});

test("only Default: no tabs, one hint; an unreadable bot file says memory is off", () => {
  render(<BotList {...list} bots={[bot("Default")]} />);
  expect($("[role=tablist]")).toBeNull();
  expect(host.textContent).toContain(B.first.title);
  const onRetry = vi.fn();
  render(<BotList {...list} bots={[bot("Default")]} unsafe="bots.json" hidden={2} onRetry={onRetry} />);
  expect($("[role=alert] p").textContent).toBe("Bot settings can’t be read; memory is off until fixed. The file is bots.json. 2 bot chats are hidden until this is fixed.");
  expect(host.textContent).not.toContain(B.first.title);
  click($("[role=alert] button"));
  expect(onRetry).toHaveBeenCalled();
});

const row = (id: string) => <li key={id}><button type="button" className="row" aria-current={id === "Two" ? "true" : undefined}>{id}</button><button type="button" className="row-more">⋯</button></li>;
const panel = { title: "Two", count: 2, onNew: no, onMore: no, onArchived: no };

test("the Chats panel: starts on the open chat, arrows move by row, Esc closes and focus goes back", () => {
  render(<BotHead {...panel} bot={bot("a")}>{() => <ul>{["One", "Two"].map(row)}</ul>}</BotHead>);
  click($(".bot-chats-btn"));
  expect($("[role=dialog]").getAttribute("aria-label")).toBe("Chats: a");
  expect(document.activeElement?.textContent).toBe("Two");
  $$(".row-more")[0].focus();
  key("ArrowDown"); // from a row's ⋯: the next row
  expect(document.activeElement?.textContent).toBe("Two");
  key("Escape");
  expect($("[role=dialog]")).toBeNull();
  expect(document.activeElement).toBe($(".bot-chats-btn"));
});

test("the Chats panel: archived chats have a way back, and opening it again starts at the chats", () => {
  function App() {
    const [archived, setArchived] = useState(false);
    return <BotHead {...panel} bot={bot("a")} archived={archived} archivedCount={3} more onArchived={setArchived}>{(close) => <button type="button" onClick={close}>{archived ? "old" : "new"}</button>}</BotHead>;
  }
  render(<App />);
  click($(".bot-chats-btn"));
  expect($(".archived-row").textContent).toBe("Archived · 3");
  click($(".archived-row"));
  expect(document.activeElement).toBe($(".back"));
  expect($(".rows").textContent).toContain("old");
  click($(".rows button")); // a row that opens its chat closes the panel
  expect($("[role=dialog]")).toBeNull();
  click($(".bot-chats-btn"));
  expect($(".rows").textContent).toContain("new");
});

test("search shows matching bots, then the app's chat rows, in place of the tabs; × clears it", () => {
  const onQuery = vi.fn();
  render(<><BotsTop query="re" onQuery={onQuery} onNew={no} /><BotList {...list} bots={[bot("a"), bot("b")]} found={{ bots: [bot("b")], chats: <ChatOwner bot="b" /> }} /></>);
  expect($("[role=tablist]")).toBeNull();
  expect($$("[data-bot]").map((r) => r.dataset.bot)).toEqual(["b"]);
  expect($(".bot-of").textContent).toBe(", in b");
  click($(`[aria-label="${B.clear}"]`));
  expect(onQuery).toHaveBeenCalledWith("");
});

test("the unread count sits on the avatar", () => {
  render(<BotList {...list} bots={[bot("a", { unread: 120 }), bot("b")]} />);
  expect($$(".bot-av .bot-count").map((e) => e.textContent)).toEqual(["99+"]);
});

test("a new bot starts with a colour no bot has, never Default's sand", () => {
  expect(nextColour([8])).toBe(1);
  expect(nextColour([8, 1, 2, 4])).toBe(3);
  expect(nextColour([1, 2, 3, 4, 5, 6, 7, 1, 8])).toBe(2);
  render(<NewBot {...form} />);
  expect($$(".swatches input")).toHaveLength(7);
});

const DRAFT: BotDraft = { name: "", role: "General", colour: 1, instructions: "", engine: "codex", model: "", effort: null };
const form = { draft: DRAFT, models: [], efforts: ["low"], canSubmit: false, onChange: no, onSubmit: no, onCancel: no };

test("Role: Down opens the list, Enter picks, Other… clears a preset to type; Enter never submits from the open list", () => {
  const onChange = vi.fn();
  const onSubmit = vi.fn();
  render(<NewBot {...form} canSubmit onChange={onChange} onSubmit={onSubmit} />);
  const role = $<HTMLInputElement>("[role=combobox]");
  role.focus();
  key("ArrowDown");
  expect($$("[role=option]")).toHaveLength(8);
  key("ArrowDown");
  expect(document.getElementById(role.getAttribute("aria-activedescendant")!)?.textContent).toContain("Code");
  key("Enter");
  expect(onChange).toHaveBeenLastCalledWith({ role: "Code" });
  key("ArrowUp");
  key("ArrowUp");
  key("Enter");
  expect(onChange).toHaveBeenLastCalledWith({ role: "" });
  expect(onSubmit).not.toHaveBeenCalled();
  expect($("[role=listbox]")).toBeNull();
});

test("errors are tied to their fields; the count is in characters; 20 bots replace the form", () => {
  render(<NewBot {...form} draft={{ ...DRAFT, instructions: "𝒜𝒜" }} errors={{ name: "name_empty" }} />);
  const name = $<HTMLInputElement>("input.field");
  expect(name.getAttribute("aria-invalid")).toBe("true");
  expect(document.getElementById(name.getAttribute("aria-describedby")!)?.textContent).toBe(B.create.error.name_empty);
  expect($(".used").textContent).toBe("2 / 2,000");
  expect($<HTMLButtonElement>("[type=submit]").disabled).toBe(true);
  render(<NewBot {...form} full={20} />);
  expect($("form")).toBeNull();
  expect(host.textContent).toContain("You have 20 bots");
});

test("Try again that reads the bots again leaves the focus on the first row, ringed for the keyboard, never on the page", () => {
  const Page = () => {
    const [unsafe, setUnsafe] = useState<"bots.json" | undefined>("bots.json");
    return <BotList {...list} bots={[bot("Default"), bot("b")]} unsafe={unsafe} onRetry={() => setUnsafe(undefined)} />;
  };
  render(<Page />);
  $("[role=alert] button").focus();
  click($("[role=alert] button"));
  expect(host.querySelector("[role=alert]")).toBeNull();
  expect(document.activeElement).toBe($('[data-bot="Default"]'));
  expect((document.activeElement as HTMLElement).dataset.ring).toBe("on");
});
