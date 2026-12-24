// S34 PR 3: the Links page's states, what may be pressed, and where the focus goes. Made-up items; no logic behind it.
import { act } from "react";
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
const SPOTS = { i1: [20, 20], i2: [80, 20], i3: [20, 80], i4: [80, 80], idea: [50, 90] } as const;
const RUN = { engine: "Codex", counts: { memories: 2, notes: 2, reads: 4 }, onFind: () => {} } as const;
const LAST = { when: "today 9:42" };
const FULL: LinksLookProps = { ...RUN, items: ITEMS, links: LINKS, spots: SPOTS, last: LAST };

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
    expect($<HTMLButtonElement>(".lk-run .act")!.disabled).toBe(true);
    expect($(".lk-meta")!.textContent).toBe("Needs at least 4 itemsYou have 2 memories and 1 note.");
    expect($(".lk-say h3")!.textContent).toBe("Too few items to link");
  });
  test("never run, none found, and all dismissed are three different things", async () => {
    await show(RUN);
    expect($(".lk-say h3")!.textContent).toBe("No suggestions yet");
    await show({ ...RUN, last: { ...LAST, items: 4 } });
    expect($(".lk-say h3")!.textContent).toBe("No links found");
    await show({ ...FULL, links: [], dismissed: 2 });
    expect($(".lk-say h3")!.textContent).toBe("No suggestions left");
  });
  test("related links and no card: the heading and what is read out do not say none was found", async () => {
    await show({ ...FULL, links: FULL.links!.filter((l) => l.kind === "related") });
    expect($(".lk-say h3")!.textContent).toBe("Nothing to review");
    expect($("[role=status]")!.textContent).toBe("Nothing to review");
  });
  test("a run shows the map without links, and Cancel; a second press of Find links does nothing", async () => {
    const onFind = vi.fn(), onCancel = vi.fn();
    await show({ ...FULL, running: true, onFind, onCancel });
    expect($$(".lk-card, .lk-map line")).toEqual([]);
    expect($$(".lk-node")).toHaveLength(4);
    expect($("[role=status]")!.textContent).toBe("Codex is reading 4 items.");
    await click($(".lk-run .act"));
    expect(onFind).not.toHaveBeenCalled();
    await click($(".lk-run .quiet"));
    expect(onCancel).toHaveBeenCalledOnce();
    expect(document.activeElement).toBe($(".lk-run .act")); // Cancel goes away with the run
  });
  test("a failed run says why and keeps the cards of the last good one", async () => {
    const error = { when: "10:05", reason: "The request timed out." };
    await show({ ...FULL, error });
    expect($("[role=alert]")!.textContent).toContain("Codex didn’t finish. The request timed out.Nothing was changed. The suggestions below are from the last run.");
    expect($(".lk-meta")!.textContent).toContain("Last run failed 10:05 · last good run 9:42");
    expect($$(".lk-card")).toHaveLength(4);
    await show({ ...RUN, error });
    expect($("[role=alert] span")!.textContent).toBe("Nothing was changed.");
    expect($$(".lk-card")).toEqual([]);
  });
  test("left out memories name the other engine", async () => {
    await show({ ...FULL, leftOut: 1 });
    expect($(".lk-meta")!.textContent).toContain("1 memory was left out. Its bot uses Claude, so Codex doesn’t get it.");
    await show({ ...FULL, leftOut: 3, engine: "Claude" });
    expect($(".lk-meta")!.textContent).toContain("3 memories were left out. Their bots use Codex, so Claude doesn’t get them.");
  });
  test("a big set: one card of each type until Show more, groups on the map, one opens", async () => {
    const onGroup = vi.fn();
    const links = [...LINKS, { ...LINKS[1], id: "dup2" }, { ...LINKS[1], id: "dup3" }];
    const big = { ...FULL, links, groups: [{ id: "g", name: "Study", count: 60, at: [50, 50] as const }], unlinked: 9, onGroup };
    await show(big);
    expect($$(".lk-card")).toHaveLength(4);
    expect($$(".lk-node")).toEqual([]);
    await click($(".lk-more"));
    expect($$(".lk-card")).toHaveLength(6);
    expect(document.activeElement!.id).toBe("link-dup2");
    $("[data-group]")!.focus();
    await click($("[data-group]"));
    expect(onGroup).toHaveBeenCalledWith("g");
    await show({ ...big, group: "g" });
    expect($$(".lk-node")).toHaveLength(5);
    expect(document.activeElement).toBe($(".lk-all"));
    await click($(".lk-all"));
    expect(onGroup).toHaveBeenLastCalledWith(null);
  });
});

describe("cards and map", () => {
  test("conflicts come first; a card says who reads each item, and what was cut", async () => {
    await show(FULL);
    expect($$(".lk-card h3").map((h) => h.textContent)).toEqual(["Conflict", "Duplicate", "Stale", "Idea"]);
    expect($$("#link-dup .lk-kind").map((k) => k.textContent)).toEqual(["Memory·Code reviewPinned", "Memory·All chatsfrom file or web"]);
    expect($("#link-con .lk-len")!.textContent).toBe("Codex read the first 1,000 of 1,475 characters.");
    expect($("#link-old .lk-why")!.textContent).toBe("The note is newer. The memory may be out of date.");
    expect($("#link-idea header span")!.textContent).toBe("Draft from 2 notes in Study");
  });
  test("a button is there only when it does something", async () => {
    await show(FULL);
    expect($$(".lk-card button")).toEqual([]);
    const onOpenNote = vi.fn();
    await show({ ...FULL, onOpenNote, onDismiss: () => {} });
    expect($$(".lk-card .act").map((b) => b.getAttribute("aria-label"))).toEqual(["Open note: Plan", "Open note: Papers"]);
    await click($(".lk-card .act"));
    expect(onOpenNote).toHaveBeenCalledWith("i3");
  });
  test("× dismisses one card and the focus goes to the next ×", async () => {
    const onDismiss = vi.fn();
    await show({ ...FULL, onDismiss });
    await click($("#link-con .lk-x"));
    expect(onDismiss).toHaveBeenCalledWith("con");
    expect(document.activeElement).toBe($("#link-dup .lk-x"));
  });
  test("the picked card is lit on the map; a dot picks its card and gives it the focus", async () => {
    await show(FULL);
    const lit = () => $$(".lk-node[data-lit]").map((n) => n.title);
    expect(lit()).toEqual(["Always run the tests.", "Plan"]);
    await click($("#link-idea"));
    expect(lit()).toEqual(["Plan", "Papers", "A new memory."]);
    await click($(".lk-node[title='Run the tests first.']"));
    expect($(".lk-card[data-picked]")!.id).toBe("link-dup");
    expect(document.activeElement!.id).toBe("link-dup");
  });
  test("type tabs filter, and the arrow keys move between them", async () => {
    await show(FULL);
    const tabs = $$("[aria-label=Type] [role=tab]");
    expect(tabs.map((t) => t.textContent)).toEqual(["All4", "Conflict1", "Duplicate1", "Stale1", "Ideas1"]);
    await key(tabs[0], { key: "ArrowLeft" });
    expect(document.activeElement).toBe(tabs[4]);
    expect($$(".lk-card").map((c) => c.id)).toEqual(["link-idea"]);
  });
  test("text from an item is text, never markup", async () => {
    await show({ ...FULL, items: { ...ITEMS, i1: { ...ITEMS.i1, text: "<img src=x onerror=alert(1)>" } } });
    expect($("#link-dup p")!.textContent).toBe("<img src=x onerror=alert(1)>");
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
