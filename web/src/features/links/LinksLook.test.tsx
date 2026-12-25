// S34 PR 3: the Links page's states, what may be pressed, and where the focus goes. Made-up items; no logic behind it.
// Where the threads run is layout.test.ts and e2e: this DOM has no sizes.
import { act, useState } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { click, key, shell } from "../../lib/test/chat-harness.tsx";
import { type ItemLink, type LinkItem, LinksLook, type LinksLookProps } from "./LinksLook.tsx";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const BOT = { id: "review", name: "Code review", role: "Code", colour: 3 } as const;
const ITEMS: Record<string, LinkItem> = {
  i1: { ref: "i1", kind: "memory", where: { bot: BOT }, text: "Run the tests first.", pinned: true },
  i2: { ref: "i2", kind: "memory", where: "all", text: "Always run the tests.", outside: true },
  i3: { ref: "i3", kind: "note", where: { folder: "Study" }, title: "Plan", text: "First 1,000 characters", read: { chars: 1000, of: 1475 } },
  i4: { ref: "i4", kind: "note", where: { folder: "Study" }, title: "Papers", text: "Two papers." },
};
const LINKS: ItemLink[] = [
  { id: "idea", kind: "idea", refs: ["i3", "i4"], draft: "A new memory." },
  { id: "dup", kind: "duplicate", refs: ["i1", "i2"], why: "Both say to run the tests." },
  { id: "old", kind: "stale", refs: ["i1", "i4"], why: "The note is newer." },
  { id: "con", kind: "conflict", refs: ["i2", "i3"], why: "They disagree." },
  { id: "rel", kind: "related", refs: ["i1", "i3"] },
];
const RUN = { engine: "Codex", counts: { memories: 2, notes: 2, reads: 4 }, onFind: () => {} } as const;
const LAST = { when: "today 9:42" };
const FULL: LinksLookProps = { ...RUN, items: ITEMS, links: LINKS, last: LAST };
/** a suggestion's stop for the keyboard: of its two labels, the one that is not left out of Tab */
const chip = (id: string) => $(`[data-chip="${id}"]:not([tabindex])`)!;
const stops = () => $$(".lk-chip:not([tabindex])");
const press = (el: Element | null, type: string, pointerType = "mouse") => act(async () => {
  el!.dispatchEvent(Object.assign(new MouseEvent(type, { bubbles: true }), { pointerType }));
});
const CARDS = LINKS.filter((l) => l.kind !== "related").map((l) => l.id);
/** dismiss and undo as the screen does them */
function Dismissing() {
  const [out, setOut] = useState<string[]>([]);
  return <LinksLook {...FULL} every={LINKS} links={LINKS.filter((l) => !out.includes(l.id))} dismissed={out} onDismiss={(id) => setOut([...out, id])} onUndo={(id) => setOut(out.filter((d) => d !== id))} />;
}

let root: Root;
let host: HTMLDivElement;
const $ = <T extends Element = HTMLElement>(sel: string) => host.querySelector<T>(sel);
const $$ = (sel: string) => [...host.querySelectorAll<HTMLElement>(sel)];
const show = (props: LinksLookProps) => act(async () => root.render(<LinksLook {...props} />));
beforeEach(() => { host = document.createElement("div"); document.body.append(host); root = createRoot(host); });
afterEach(async () => { await act(async () => root.unmount()); host.remove(); });

describe("states", () => {
  test("before the counts are read there is only the title: no number is guessed, no button is dead", async () => {
    await show({});
    expect($("h2")!.textContent).toBe("Links");
    expect($$("button")).toEqual([]);
  });
  test("under 4 items Find links is off and says why", async () => {
    await show({ ...RUN, counts: { memories: 2, notes: 1, reads: 3 } });
    expect($<HTMLButtonElement>(".lk-run .lk-find")!.disabled).toBe(true);
    expect($(".lk-meta")!.textContent).toBe("Needs at least 4 itemsYou have 2 memories and 1 note.");
    expect($(".lk-msg h3")!.textContent).toBe("Too few items to link");
  });
  test("never run, none found, and all dismissed are three different things", async () => {
    await show(RUN);
    expect($(".lk-msg h3")!.textContent).toBe("No suggestions yet");
    await show({ ...RUN, last: { ...LAST, items: 4 } });
    expect($(".lk-msg h3")!.textContent).toBe("No links found");
    await show({ ...FULL, links: [], every: LINKS, dismissed: CARDS });
    expect($(".lk-msg h3")!.textContent).toBe("No suggestions left");
  });
  test("related links and no card: the heading and what is read out do not say none was found", async () => {
    await show({ ...FULL, links: FULL.links!.filter((l) => l.kind === "related") });
    expect($(".lk-msg h3")!.textContent).toBe("Nothing to review");
    expect($("p.sr")!.textContent).toBe("Nothing to review");
    expect($(".lk-notes")!.textContent).toBe("1 related link needs no action.");
  });
  test("a run shows dots and Cancel only, and the focus is not lost when the buttons change", async () => {
    const onCancel = vi.fn();
    const props = { ...FULL, onCancel };
    await show(props);
    await show({ ...props, running: true });
    expect($$(".lk-it, .lk-chip, .lk-slip, .lk-threads path")).toEqual([]);
    expect($$(".lk-dust small").map((d) => d.textContent)).toEqual(["1 item", "1 item", "2 items"]);
    expect($("p.sr")!.textContent).toBe("Codex is reading 4 items.");
    expect($$(".lk-run button").map((b) => b.textContent)).toEqual(["Cancel"]);
    expect(document.activeElement).toBe($(".lk-run button"));
    await click($(".lk-run button"));
    expect(onCancel).toHaveBeenCalledOnce();
    await show(props);
    expect(document.activeElement).toBe($(".lk-run .lk-find"));
    expect($("p.sr")!.textContent).toBe("Stopped. Nothing was changed.");
  });
  test("a failed run says why, keeps the cards of the last good one, and has one button to try again", async () => {
    const error = { when: "10:05", reason: "The request timed out." };
    await show({ ...FULL, error, onRetry: () => {} });
    expect($("[role=alert]")!.textContent).toContain("Codex didn’t finish.The request timed out. Nothing was changed. The suggestions below are from the last run.");
    expect($(".lk-meta")!.textContent).toContain("Last run failed 10:05 · last good run 9:42");
    expect(stops()).toHaveLength(4);
    expect($(".lk-find")).toBeNull();
    await show({ ...RUN, error });
    expect($("[role=alert] p")!.textContent).toBe("The request timed out. Nothing was changed.");
    expect($$(".lk-chip")).toEqual([]);
  });
  test("a read that failed again says the map may be old, and Try again reads again", async () => {
    const onReread = vi.fn();
    await show({ ...FULL, reread: true, onReread });
    expect($("[role=alert]")!.textContent).toBe("Couldn’t read your memories and notes again.This map may be out of date. Nothing was changed.Try again");
    expect(stops()).toHaveLength(4);
    expect($(".lk-find")).not.toBeNull();
    await click($("[role=alert] button"));
    expect(onReread).toHaveBeenCalledOnce();
  });
  test("left out memories name the other engine", async () => {
    await show({ ...FULL, leftOut: 1 });
    expect($(".lk-meta")!.textContent).toContain("1 memory was left out. Its bot uses Claude, so Codex doesn’t get it.");
    await show({ ...FULL, leftOut: 3, engine: "Claude" });
    expect($(".lk-meta")!.textContent).toContain("3 memories were left out. Their bots use Codex, so Claude doesn’t get them.");
  });
  test("suggestions that went because items changed are counted, never \"nothing found\"", async () => {
    await show({ ...RUN, items: ITEMS, links: [], last: { ...LAST, items: 6 }, gone: 2 });
    expect($(".lk-msg h3")!.textContent).toBe("Your items changed");
    expect($("p.sr")!.textContent).toBe("Your items changed");
    expect(host.textContent).not.toContain("No links found");
    await show({ ...FULL, gone: 2 });
    expect($(".lk-notes")!.textContent).toContain("2 suggestions are gone because their items changed, were deleted or stopped being shared after the last run.");
    // no suggestion and nothing gone: another item being edited or deleted says nothing
    await show({ ...RUN, items: ITEMS, links: [], last: { ...LAST, items: 6 }, gone: 0 });
    expect($(".lk-msg h3")!.textContent).toBe("No links found");
  });
  test("filters that leave nothing say so and can be cleared, and no item moves", async () => {
    const onFilter = vi.fn();
    await show({ ...FULL, links: [], every: LINKS, filter: { bot: "review", scope: "note" }, onFilter });
    expect($(".lk-msg h3")!.textContent).toBe("No suggestions match these filters.");
    expect($$(".lk-it")).toHaveLength(5);
    await click($(".lk-msg button"));
    expect(onFilter).toHaveBeenCalledWith({ bot: null, scope: "both" });
  });
});

describe("the map", () => {
  test("three columns by who can read, every item with its words", async () => {
    await show(FULL);
    expect($$(".lk-col h3").map((h) => h.textContent)).toEqual(["All chats", "Code review", "Ideas, not saved", "Notes · Study"]);
    expect($$(".lk-w").map((i) => i.textContent)).toEqual(["Always run the tests.", "Run the tests first.", "A new memory.", "Plan", "Papers"]);
    expect($('[data-ref="i2"] [role=img]')!.getAttribute("aria-label")).toBe("Memory, from file or web");
  });
  test("above 24 items one without a link is a dot", async () => {
    const many = Object.fromEntries(Array.from({ length: 30 }, (_, n): [string, LinkItem] => [`i${n + 1}`, { ref: `i${n + 1}`, kind: "memory", where: "all", text: `Memory ${n + 1}` }]));
    await show({ ...FULL, items: many, links: [{ id: "dup", kind: "duplicate", refs: ["i1", "i2"] }] });
    expect($$(".lk-it")).toHaveLength(2);
    expect($(".lk-dust small")!.textContent).toBe("28 more with no links");
  });
  // no sizes here, so no line has a place for its label: every suggestion is named at both its ends
  test("every suggestion is named at its ends, with where the other one is; one stop each; a related link has none", async () => {
    await show(FULL);
    expect(stops()).toHaveLength(4);
    expect($$(".lk-chip").map((c) => c.textContent).sort()).toEqual([
      "Conflict with All chats", "Conflict with Notes · Study", "Duplicate with All chats", "Duplicate with Code review",
      "Idea from 2 items", "Idea used in a draft", "Idea used in a draft", "Stale newer in Notes · Study", "Stale older in Code review",
    ].map((t) => t.replaceAll(" · ", "\u00a0·\u00a0")));
    // the second label of a suggestion is for the eye and the pointer only
    expect($$(".lk-chips li[aria-hidden] .lk-chip").map((c) => c.tabIndex)).toEqual([-1, -1, -1, -1, -1]);
    expect(chip("dup").getAttribute("aria-label")).toBe("Duplicate: Run the tests first. and Always run the tests.");
    expect(chip("idea").getAttribute("aria-label")).toBe("Idea: A new memory.");
    expect($$('.lk-threads path[data-link="rel"]')).toHaveLength(1);
    expect($('.lk-threads path[data-link="idea"]')!.getAttribute("d")!.match(/M/g)).toHaveLength(2);
  });
  test("two ends under the same heading say which item: the start of its text in whole characters, or a note's title", async () => {
    // two bots with one name, so every line is long and both headings read alike
    const twin = (id: string) => ({ bot: { ...BOT, id, name: "Twin" } });
    const left = ["ที่".repeat(30), `${"a".repeat(27)} bcd`, "b".repeat(28), "<img src=x>", `${"ก".repeat(27)}แมว`];
    const items: Record<string, LinkItem> = {};
    left.forEach((text, i) => {
      items[`a${i}`] = { ref: `a${i}`, kind: "memory", where: twin("x"), text };
      items[`b${i}`] = { ref: `b${i}`, kind: "memory", where: twin("y"), text: `other ${i}` };
    });
    for (const title of ["Plan", "Papers", "Diary", "Drafts"]) items[title] = { ref: title, kind: "note", where: { folder: "Study" }, title, text: "body" };
    const links: ItemLink[] = [
      ...left.map((_, i): ItemLink => ({ id: `l${i}`, kind: i === 2 ? "stale" : "conflict", refs: [`a${i}`, `b${i}`] })),
      ...["Papers", "Diary", "Drafts"].map((to): ItemLink => ({ id: to, kind: "duplicate", refs: ["Plan", to] })),
    ];
    await show({ ...FULL, items, links });
    const said = $$(".lk-chip[data-at]").map((c) => c.textContent);
    expect(said).toEqual(expect.arrayContaining([
      `Conflict with “${"ที่".repeat(28)}…”`, `Conflict with “${"a".repeat(27)}…”`, "Conflict with “<img src=x>”", `Conflict with “${"ก".repeat(27)}…”`,
      "Stale newer: “other 2”", `Stale older: “${"b".repeat(28)}”`,
    ]));
    expect(said).toContain("Duplicate with “Plan”");
    expect($(".lk-chip img")).toBeNull();
  });
  test("the end of a suggestion used last is the one the focus returns to", async () => {
    await show(FULL);
    const other = $('[data-chip="dup"][tabindex]')!, at = other.dataset.at;
    await click(other);
    await key($(".lk-slip")!, { key: "Escape" });
    expect(chip("dup").dataset.at).toBe(at);
    expect(document.activeElement).toBe(chip("dup"));
  });
  test("pointing lights a suggestion and its two items; pressing a linked item keeps its links lit", async () => {
    await show(FULL);
    const lit = () => ({ items: $$(".lk-it[data-on]").map((i) => i.dataset.ref).sort(), dimmed: $(".lk-back")!.hasAttribute("data-lit") });
    const off = { items: [], dimmed: false };
    expect(lit()).toEqual(off);
    await press(chip("con"), "pointerover");
    expect(lit()).toEqual({ items: ["i2", "i3"], dimmed: true });
    await press($(".lk-col h3"), "pointerover");
    expect(lit()).toEqual(off);
    await press(chip("con"), "pointerover", "touch"); // a finger does not hover
    expect(lit()).toEqual(off);
    const item = () => $('[data-ref="i2"] button')!;
    expect(item().getAttribute("aria-description")).toBe("Duplicate, Conflict");
    await click(item());
    expect(item().getAttribute("aria-pressed")).toBe("true");
    expect(lit()).toEqual({ items: ["i1", "i2", "i3"], dimmed: true });
    await click(item());
    expect(lit()).toEqual(off);
    await click(item());
    await click($(".lk-map")); // a tap on empty space puts it out
    expect(lit()).toEqual(off);
  });
  test("a label opens the pair with both full texts over a still map; Escape closes it and the focus goes back", async () => {
    await show(FULL);
    await click(chip("dup"));
    expect($$(".lk-slip .lk-full").map((p) => p.textContent)).toEqual(["Run the tests first.", "Always run the tests."]);
    expect($$(".lk-slip .lk-kind").map((k) => k.textContent)).toEqual(["Memory·Code reviewPinned", "Memory·All chatsfrom file or web"]);
    expect(document.activeElement).toBe($(".lk-slip"));
    expect($(".lk-back")!.hasAttribute("inert")).toBe(true);
    await key($(".lk-slip")!, { key: "Escape" });
    expect($(".lk-slip")).toBeNull();
    expect($(".lk-back")!.hasAttribute("inert")).toBe(false);
    expect(document.activeElement).toBe(chip("dup"));
  });
  test("a pair says what was cut and why; an idea says what its draft came from", async () => {
    await show(FULL);
    await click(chip("con"));
    expect($(".lk-slip .lk-len")!.textContent).toBe("Codex read the first 1,000 of 1,475 characters.");
    await click($(".lk-map")); // a click outside closes it
    await click(chip("old"));
    expect($(".lk-slip .lk-why")!.textContent).toBe("The note is newer.");
    expect($(".lk-slip .lk-foot")!.textContent).toBe("The memory may be out of date.");
    await click($(".lk-map"));
    await click(chip("idea"));
    expect($(".lk-slip .lk-ttl")!.textContent).toBe("IdeaSuggested by Codex");
    expect($(".lk-slip .lk-from")!.textContent).toBe("Draft from 2 notes in Study");
    expect($(".lk-slip .lk-full")!.textContent).toBe("A new memory.");
  });
  test("a button is there only when it does something", async () => {
    await show(FULL);
    await click(chip("con"));
    expect($$(".lk-slip button").map((b) => b.textContent)).toEqual(["Back to map"]);
    const onOpenNote = vi.fn();
    await show({ ...FULL, onOpenNote, onDismiss: () => {} });
    expect($$(".lk-slip button").map((b) => b.textContent)).toEqual(["Back to map", "Open note", "Dismiss, keep both"]);
    await click($(".lk-slip .lk-item .act"));
    expect(onOpenNote).toHaveBeenCalledWith("i3");
  });
  test("Back to map closes without dismissing", async () => {
    const onDismiss = vi.fn();
    await show({ ...FULL, onDismiss });
    await click(chip("con"));
    await click($(".lk-slip .lk-hd button"));
    expect($(".lk-slip")).toBeNull();
    expect(onDismiss).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(chip("con"));
  });
  test("Dismiss takes the line away and Undo brings it back; no item moves", async () => {
    await act(async () => root.render(<Dismissing />));
    const items = () => $$(".lk-it").map((i) => i.textContent);
    const before = items();
    await click(chip("con"));
    await click($(".lk-slip .lk-foot button"));
    expect($(".lk-slip")).toBeNull();
    expect($('[data-chip="con"]')).toBeNull();
    expect($(".lk-done span")!.textContent).toBe("Dismissed. Both are kept.");
    expect(document.activeElement).toBe($(".lk-done button"));
    expect(items()).toEqual(before);
    await click($(".lk-done button"));
    expect($(".lk-done")).toBeNull();
    expect($("p.sr")!.textContent).toBe("Undone.");
    expect(document.activeElement).toBe(chip("con"));
  });
  test("type tabs filter the lines, keep every item, and the arrow keys move between them", async () => {
    await show(FULL);
    const tabs = $$("[aria-label=Type] [role=tab]");
    expect(tabs.map((t) => t.textContent)).toEqual(["All4", "Conflict1", "Duplicate1", "Stale1", "Ideas1"]);
    await key(tabs[0], { key: "ArrowLeft" });
    expect(document.activeElement).toBe(tabs[4]);
    expect(stops().map((c) => c.dataset.type)).toEqual(["idea"]);
    expect($$(".lk-it")).toHaveLength(5);
  });
  test("text from an item is text, never markup", async () => {
    await show({ ...FULL, items: { ...ITEMS, i1: { ...ITEMS.i1, text: "<img src=x onerror=alert(1)>" } } });
    await click(chip("dup"));
    expect($(".lk-slip .lk-full")!.textContent).toBe("<img src=x onerror=alert(1)>");
    expect($("img")).toBeNull();
  });
});

describe("in the app", () => {
  test("the button after Notes opens it, Notes takes its place, and × or Esc gives the focus back", async () => {
    const { $ } = await shell();
    const links = $("button[aria-label=Links]")!;
    expect(links.previousElementSibling!.getAttribute("aria-label")).toBe("Notes");
    const open = async () => {
      await click(links);
      for (let i = 0; i < 200 && !$(".pane.links"); i++) await act(async () => void (await new Promise((r) => setTimeout(r, 10)))); // a lazy chunk
    };
    await open();
    expect($(".pane.links h2")!.textContent).toBe("Links");
    expect(links.getAttribute("aria-current")).toBe("page");
    await click($(".lk-close"));
    expect($(".pane.links")).toBeNull();
    expect(document.activeElement).toBe(links);
    await open();
    await key($(".pane.links main")!, { key: "Escape" });
    expect($(".pane.links")).toBeNull();
    await open();
    await click($("button[aria-label=Notes]"));
    expect($(".pane.links")).toBeNull();
  });
});
