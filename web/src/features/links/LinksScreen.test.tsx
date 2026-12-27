// S34: the page and its commands: a run that goes on while the page is closed, cancel, failure, the changes and Undo.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { L } from "../../copy/links.ts";
import { N } from "../../copy/notes.ts";
import { T } from "../../copy/strings.ts";
import { click, key } from "../../lib/test/chat-harness.tsx";
import type { Api } from "../chat/chat.ts";
import { visible } from "./LinksNote.tsx";
import { LinksScreen, type LinksShelf } from "./LinksScreen.tsx";
import type { LinksData, RunCard, RunItem } from "./model.ts";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const ITEMS: RunItem[] = [
  { ref: "i1", kind: "memory", scope: "all", note: { id: "a", text: "Use metric units." } },
  { ref: "i2", kind: "memory", scope: "all", note: { id: "b", text: "Use imperial units." } },
  { ref: "i3", kind: "note", id: "n-1", folder: "Study", title: "Units", text: "Metric.", chars: 7, rev: "r" },
  { ref: "i4", kind: "note", id: "n-2", folder: "Study", title: "Plan", text: "Read.", chars: 5, rev: "r" },
];
const BOTS = [{ id: "default", name: "Default", role: "General", color: 8 }, { id: "study", name: "Study", role: "Tag", color: 2 }];
const BEFORE: LinksData = { engine: "codex", items: ITEMS, over: 0, otherEngine: 0, result: null };
const AFTER: LinksData = { ...BEFORE, result: { at: Date.now(), gone: [], read: 4, items: ITEMS, over: 0, otherEngine: 0, cards: [{ kind: "conflict", refs: ["i1", "i3"], why: "They disagree.", draft: null }] } };

let root: Root;
let host: HTMLDivElement;
let shelf: LinksShelf;
let asked: { cmd: string; args?: unknown; yes: (v: unknown) => void; no: (e: unknown) => void }[];
const api = { invoke: (cmd: string, args?: unknown) => new Promise((yes, no) => asked.push({ cmd, args, yes, no })) } as unknown as Api;
const answer = (cmd: string, value: unknown, fail = false) => act(async () => {
  const at = asked.findIndex((a) => a.cmd === cmd);
  const [a] = asked.splice(at, 1);
  (fail ? a.no : a.yes)(value);
});
let unsaved: string[] = [];
const onOpenNote = vi.fn();
const onOpenMemory = vi.fn();
const onClose = vi.fn();
const open = () => act(async () => root.render(<LinksScreen api={api} shelf={shelf} bots={BOTS} unsaved={() => unsaved} onOpenNote={onOpenNote} onOpenMemory={onOpenMemory} behind={false} narrow={false} onClose={onClose} />));
const $ = (sel: string) => host.querySelector<HTMLElement>(sel);
beforeEach(() => {
  asked = [];
  shelf = { data: null, running: false, asked: 0, dismissed: new Set() };
  host = document.createElement("div"); document.body.append(host); root = createRoot(host);
});
afterEach(async () => { await act(async () => root.unmount()); host.remove(); onOpenNote.mockClear(); onClose.mockClear(); onOpenMemory.mockClear(); });

test("a run goes on while the page is closed, and its cards are there on the way back", async () => {
  await open();
  await answer("links_view", BEFORE);
  await click($(".lk-run .lk-find"));
  expect(asked.map((a) => a.cmd)).toEqual(["links_run"]);
  await act(async () => root.render(<div />));
  await answer("links_run", AFTER);
  await open();
  await click($(".lk-chip"));
  expect($(".lk-slip")!.textContent).toContain("They disagree.");
  // an old view answering after a newer run never takes the result away
  await answer("links_view", AFTER);
  await click($(".lk-slip .lk-foot button"));
  expect($(".lk-chip")).toBeNull();
  expect($(".lk-msg h3")!.textContent).toBe("No suggestions left");
  await click($(".lk-done button"));
  expect($(".lk-chip")).not.toBeNull();
});
test("a read that fails over a map says so, and Try again reads again", async () => {
  await open();
  await answer("links_view", AFTER);
  await act(async () => root.render(<div />));
  await open();
  await answer("links_view", { kind: "memory_unavailable", message: "x" }, true);
  expect($("[role=alert]")!.textContent).toContain("Couldn’t read your memories and notes again.");
  expect($(".lk-chip")).not.toBeNull();
  await click($("[role=alert] button"));
  await answer("links_view", AFTER);
  expect($("[role=alert]")).toBeNull();
});
test("cancel is no error; a failure says why and Try again runs once more", async () => {
  await open();
  await answer("links_view", BEFORE);
  await click($(".lk-run .lk-find"));
  await click($(".lk-run .quiet:not(.lk-find)"));
  await answer("links_cancel", null);
  await answer("links_run", { kind: "links_cancelled", message: "cancelled" }, true);
  expect($("[role=alert]")).toBeNull();
  await click($(".lk-run .lk-find"));
  await answer("links_run", { kind: "links_timeout", message: "secret words of a log" }, true);
  expect($("[role=alert]")!.textContent).toContain("The request timed out after 2 minutes.");
  expect(host.textContent).not.toContain("secret words");
  await click($("[role=alert] button"));
  expect(asked.map((a) => a.cmd).filter((c) => c !== "links_view")).toEqual(["links_run"]); // the views are the reads after each run
});
test("a run that fails reads again, so the count beside Find links is of now", async () => {
  await open();
  await answer("links_view", BEFORE);
  await click($(".lk-run .lk-find"));
  await answer("links_run", { kind: "links_few", message: "x" }, true);
  await answer("links_view", { ...BEFORE, items: ITEMS.slice(0, 3) });
  expect($(".lk-meta")!.textContent).toBe("Needs at least 4 itemsYou have 2 memories and 1 note.");
});
test("when nothing can be read the page says so and reads again on Try again", async () => {
  await open();
  await answer("links_view", { kind: "memory_unavailable", message: "x" }, true);
  expect($("[role=alert]")!.textContent).toContain("Couldn’t read your memories and notes.");
  await click($("[role=alert] button"));
  await answer("links_view", AFTER);
  await click($(".lk-chip"));
  await click($(".lk-slip .lk-item .act"));
  expect(onOpenNote).toHaveBeenCalledWith("n-1");
});
test("a read that works ends the read's error, and a run's failure stays", async () => {
  await open();
  await answer("links_view", { kind: "memory_unavailable", message: "x" }, true);
  await act(async () => root.render(<div />));
  await open();
  await answer("links_view", BEFORE);
  expect($("[role=alert]")).toBeNull();
  await click($(".lk-run .lk-find"));
  await answer("links_run", { kind: "links_stopped", message: "x" }, true);
  await act(async () => root.render(<div />));
  await open();
  await answer("links_view", BEFORE);
  expect($("[role=alert]")!.textContent).toContain("Codex stopped before it answered.");
});
test("after a run that failed or could not start, the focus is kept or Escape still leaves the page", async () => {
  await open();
  await answer("links_view", BEFORE);
  const escape = () => act(async () => { document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })); });
  // as with the keyboard: the focus is on the button that goes away
  await act(async () => $(".lk-run .lk-find")!.focus());
  await click($(".lk-run .lk-find"));
  await answer("links_run", { kind: "links_failed", message: "x" }, true);
  expect(document.activeElement).toBe($(".lk-msg button"));
  await escape();
  expect(onClose).toHaveBeenCalledTimes(1);
  await act(async () => (document.activeElement as HTMLElement).blur());
  await escape();
  expect(onClose).toHaveBeenCalledTimes(2);
  // under 4 items: Find links is off and takes no focus
  await answer("links_view", { ...BEFORE, items: ITEMS.slice(0, 2) });
  await escape();
  expect(onClose).toHaveBeenCalledTimes(3);
});

const card = (offers: Partial<RunCard>): LinksData =>
  ({ ...AFTER, result: { ...AFTER.result!, cards: [{ kind: "conflict", refs: ["i1", "i2"], why: "They disagree.", draft: null, ...offers }] } });
const $$ = (sel: string) => [...host.querySelectorAll<HTMLElement>(sel)];
const press = (words: string, nth = 0) => click($$("button").filter((b) => b.textContent === words)[nth]!);
/** the page with its one suggestion opened */
const opened = async (data: LinksData) => {
  await open();
  await answer("links_view", data);
  await click($(".lk-chip"));
};
const sent = () => asked.filter((a) => a.cmd === "links_change").map((a) => a.args);
const line = (did: "deleted" | "added" | "edited" | "merged", text: string, pinLeft = false) => ({ did, stale: false, text, pinLeft });

test("a delete is sent for the run it was seen in, leaves an Undo line with the focus, and Undo takes it back", async () => {
  const two = card({ delete: ["i1", "i2"] });
  await opened(two);
  await press("Delete memory", 1);
  expect(sent()).toEqual([{ at: two.result!.at, kind: "conflict", refs: ["i1", "i2"], act: { do: "delete", item: "i2" } }]);
  await press("Delete memory"); // a second press while the first is out writes nothing
  expect(sent()).toHaveLength(1);
  await answer("links_change", { ...two, result: { ...two.result!, cards: [] }, undo: line("deleted", "Use imperial units.", true) });
  expect($(".lk-did")!.textContent).toBe("Deleted a memory: “Use imperial units.”. It was pinned. The pin did not move.");
  expect(document.activeElement).toBe($(".lk-done button"));
  expect($(".lk-msg h3")!.textContent).toBe(L.allDone);
  await press("Undo");
  expect(asked.map((a) => a.cmd)).toEqual(["links_undo"]);
  await answer("links_undo", two);
  expect($(".lk-done")).toBeNull();
  expect(document.activeElement).toBe($(".lk-chip"));
});
test("a refused press and a refused Undo say why, and nothing on screen is dropped", async () => {
  await opened({ ...card({ keep: ["i1"] }), undo: line("edited", "x") });
  await press("Keep this one");
  await answer("links_change", { kind: "links_deleted", message: "i2" }, true);
  expect($(".lk-slip [role=alert]")!.textContent).toBe(L.lost("deleted", "memory", "Use imperial units."));
  // nothing on the card changes anything any more, and the focus did not fall to the page
  expect($$(".lk-slip button").map((b) => b.textContent)).toEqual([L.back, L.dismiss.conflict]);
  expect($(".lk-slip")!.contains(document.activeElement)).toBe(true);
  expect(asked).toEqual([]);
  await press("Undo");
  await answer("links_undo", { kind: "links_undo_changed", message: "deleted" }, true);
  // why and what can be undone now go on screen at once: the dead change never stands as "Before that"
  expect($(".lk-done [role=alert]")).toBeNull();
  await answer("links_view", { ...AFTER, undo: line("merged", "both") });
  expect($(".lk-done [role=alert]")!.textContent).toBe(L.cantUndo.deleted);
  expect($(".lk-did")!.textContent).toBe("Before that: merged two memories: “both”");
  await press("Undo");
  await answer("links_undo", { kind: "memory_pin_limit", message: "x" }, true);
  expect($(".lk-done [role=alert]")!.textContent).toBe(L.undoFailed("memory_pin_limit"));
  expect($(".lk-did")).toBeNull();
});
test("both kinds of Undo that can never be done have their own words", async () => {
  for (const why of ["bot", "edited"]) {
    shelf = { data: null, running: false, asked: 0, dismissed: new Set() };
    await open();
    await answer("links_view", { ...AFTER, undo: line("edited", "x") });
    $(".lk-done button")!.focus(); // a key press leaves the focus on the button; a scripted click does not
    await press("Undo");
    await answer("links_undo", { kind: "links_undo_changed", message: why }, true);
    // the read that follows takes the button away: the focus stays on the line
    await answer("links_view", AFTER);
    expect($(".lk-done [role=alert]")!.textContent).toBe(L.cantUndo[why]);
    expect($(".lk-done button")).toBeNull();
    expect(document.activeElement).toBe($(".lk-done"));
    await act(async () => root.render(<div />));
    asked = [];
  }
});
test("leaving the page tells Rust and drops the Undo line", async () => {
  await open();
  await answer("links_view", { ...AFTER, undo: line("added", "x") });
  expect($(".lk-done")).not.toBeNull();
  await act(async () => root.render(<div />));
  expect(asked.map((a) => a.cmd)).toEqual(["links_leave"]);
  await open();
  expect($(".lk-done")).toBeNull();
});
test("a press that must ask first shows both texts, and Cancel or Esc writes nothing", async () => {
  await opened(card({ delete: ["i1"], confirm: ["i1"] }));
  await press("Delete memory");
  expect(sent()).toEqual([]);
  expect($$(".lk-slip .lk-full").map((p) => p.textContent)).toEqual(["Use metric units.", "Use imperial units."]);
  expect(document.activeElement!.textContent).toBe("Cancel");
  await key(document.activeElement!, { key: "Escape" });
  expect($(".lk-will")).toBeNull();
  expect(onClose).not.toHaveBeenCalled();
  expect(document.activeElement!.textContent).toBe("Delete memory");
  await press("Delete memory");
  await click($(".lk-slip .danger"));
  expect(sent()).toMatchObject([{ act: { do: "delete", item: "i1", confirmed: true } }]);
});
test("the yes carries back exactly the readers that were shown as losing the note", async () => {
  const loses = { bots: ["Study", "Code"], limited: true };
  const data = card({ refs: ["i1", "i3"], delete: ["i1"], confirm: ["i1"], loses });
  await opened(data);
  await press("Delete memory");
  expect($(".lk-says")!.textContent).toBe(`${L.ask.bots(loses.bots)} ${L.ask.limited}`);
  await click($(".lk-slip .danger"));
  expect(sent()).toStrictEqual([{ at: data.result!.at, kind: "conflict", refs: ["i1", "i3"], act: { do: "delete", item: "i1", confirmed: true, loses } }]);
});
test("readers that changed while asking delete nothing: the new list is read and asked again", async () => {
  const data = card({ refs: ["i1", "i3"], delete: ["i1"], confirm: ["i1"], loses: { bots: ["Study"], limited: false } });
  await opened(data);
  await press("Delete memory");
  await click($(".lk-slip .danger"));
  await answer("links_change", { kind: "links_confirm", message: "x" }, true);
  const now = { bots: [], limited: false };
  await answer("links_view", card({ refs: ["i1", "i3"], delete: ["i1"], confirm: ["i1"], loses: now }));
  expect($(".lk-slip [role=alert]")!.textContent).toBe(L.ask.moved);
  expect($(".lk-says")!.textContent).toBe(L.ask.unknown);
  expect(document.activeElement!.textContent).toBe("Cancel");
  asked = [];
  await click($(".lk-slip .danger"));
  expect(sent()).toMatchObject([{ act: { loses: now } }]);
});
test("Edit… never chooses All chats by itself, and keeps typed text until Discard", async () => {
  await opened(card({ kind: "idea", refs: ["i3", "i4"], draft: "A draft.", edit: true, add: false }));
  expect(host.textContent).not.toContain(L.addMemory);
  await press(L.edit);
  const field = $(".lk-form textarea") as HTMLTextAreaElement;
  const who = $(".lk-form select") as HTMLSelectElement;
  expect(field.value).toBe("A draft.");
  expect(who.value).toBe("");
  expect([...who.options].map((o) => o.textContent)).toEqual([L.choose, L.allChats, "Study"]);
  const save = () => $$(".lk-slip button").find((b) => b.textContent === L.save) as HTMLButtonElement;
  expect(save().disabled).toBe(true);
  await act(async () => { who.value = "study"; who.dispatchEvent(new Event("change", { bubbles: true })); });
  await key(field, { key: "Escape" });
  expect($(".lk-discard")!.textContent).toBe(L.discardAsk);
  await key(document.activeElement!, { key: "Escape" });
  expect($(".lk-discard")).toBeNull();
  await click(save());
  expect(sent()).toMatchObject([{ act: { do: "save", bot: "study", text: "A draft." } }]);
});
test("Open memory goes to that memory", async () => {
  await opened(card({ open: "i2" }));
  await press(L.openMemory);
  expect(onOpenMemory).toHaveBeenCalledWith("b");
});

const by = (level: "always" | "relevant" | null, ...agents: string[]) => agents.map((a) => ({ agent: a === "Default" ? "default" : a, name: a, engine: "codex", level }));
const units = { id: "n-1", title: "Units", folder: "Study", tags: ["school"], more: false, text: "Metric.", seenBy: by("relevant", "Study") };
const plan = { id: "n-2", title: "Plan\u202e", folder: "Study", tags: [], more: true, text: "Read\u200b.", seenBy: [...by("always", "Default"), ...by("relevant", "Study")] };
const kept = { ticket: 7, gone: plan, kept: units, links: 2, lost: plan.seenBy, after: units.seenBy, gained: [], unshare: false, text: null };
const TWO: LinksData = { ...AFTER, result: { ...AFTER.result!, cards: [{ kind: "duplicate", refs: ["i3", "i4"], why: "The same.", draft: null, keep: ["i3", "i4"], edit: true }] } };
const sentFor = (cmd: string) => asked.find((a) => a.cmd === cmd)!.args as Record<string, unknown>;
const button = (words: string) => $$("button").find((b) => b.textContent === words)!;
/** a second press that comes late enough to be meant */
const later = () => { const now = performance.now(); vi.spyOn(performance, "now").mockReturnValue(now + 1000); };
const esc = async () => { await key(document.activeElement!, { key: "Escape" }); };
const type = (text: string) => act(async () => {
  const field = $("textarea") as HTMLTextAreaElement;
  Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(field, text);
  field.dispatchEvent(new Event("input", { bubbles: true }));
});

test("keeping one note shows both whole texts first, and only a second press that was meant deletes", async () => {
  unsaved = ["n-9"];
  await opened(TWO);
  await press(L.notes.keepThis);
  expect(sentFor("links_note_view")).toEqual({ at: TWO.result!.at, kind: "duplicate", refs: ["i3", "i4"], ask: { do: "keep", keep: "i3" }, unsaved: ["n-9"] });
  await answer("links_note_view", kept);
  const slip = $(".lk-slip")!.textContent!;
  expect($(".lk-slip h3")!.textContent).toBe("Delete “Plan⟨U+202E⟩”?");
  expect(slip).toContain("Read⟨U+200B⟩.");
  expect(slip).toContain("Who sees it: Default in Codex chats (always) and Study");
  expect(slip).toContain("Can no longer read the deleted text: Default in Codex chats (always) and Study.");
  expect(slip).toContain("Tags: school");
  expect(slip).toContain(L.notes.moreGone);
  expect(slip).toContain("2 notes link to the deleted one.");
  expect(slip).not.toContain("Can no longer read “Units”");
  expect(document.activeElement).toBe(button(L.cancel));
  await click(button(L.cancel));
  expect(document.activeElement!.textContent).toBe(L.notes.keepThis);
  await press(L.notes.keepThis);
  await answer("links_note_view", kept);
  // too soon after the first press, and the second click of a double click: neither reaches Rust
  await click(button(L.notes.delete));
  later();
  await act(async () => { button(L.notes.delete).dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 2 })); });
  expect(asked).toEqual([]);
  await click(button(L.notes.delete));
  expect(sentFor("links_note_apply")).toEqual({ at: TWO.result!.at, kind: "duplicate", refs: ["i3", "i4"], ticket: 7, unsaved: ["n-9"] });
  await answer("links_note_apply", { ...TWO, waiting: 1, result: { ...TWO.result!, cards: [] }, undo: { did: "deleted", note: true, stale: false, text: "Plan", pinLeft: false } });
  expect($(".lk-slip")).toBeNull();
  expect($(".lk-did")!.textContent).toBe("Deleted a note: “Plan”");
  expect(document.activeElement).toBe($(".lk-done button"));
  expect($(".lk-head .lk-warn")!.textContent).toBe(L.notes.waiting(1));
  unsaved = ["n-1"];
  $(".lk-done button")!.focus();
  await press("Undo");
  expect(sentFor("links_undo")).toEqual({ unsaved: ["n-1"] });
  await answer("links_undo", { kind: "links_unsaved", message: "i3" }, true);
  expect($(".lk-done [role=alert]")!.textContent).toBe(L.notes.undoFailed("links_unsaved"));
  unsaved = [];
  vi.restoreAllMocks();
});

test("a question that no longer holds is asked again; a refusal says why and keeps the focus on the card", async () => {
  await opened(TWO);
  await press(L.notes.keepThis);
  await answer("links_note_view", kept);
  later();
  await click(button(L.notes.delete));
  await answer("links_note_apply", { kind: "links_confirm", message: "" }, true);
  await answer("links_note_view", { ...kept, ticket: 8 });
  expect($(".lk-slip [role=alert]")!.textContent).toBe(L.notes.moved);
  expect(document.activeElement).toBe(button(L.cancel));
  later();
  await click(button(L.notes.delete));
  await answer("links_note_apply", { kind: "links_unsaved", message: "i4" }, true);
  expect($(".lk-slip [role=alert]")!.textContent).toBe(L.notes.unsaved("Plan"));
  expect(document.activeElement!.textContent).toBe(L.notes.keepThis);
  await press(L.notes.keepThis);
  await answer("links_note_view", { kind: "links_moved", message: "i4" }, true);
  expect($(".lk-slip [role=alert]")!.textContent).toBe(L.lost("moved", "note", "Plan"));
  expect($$(".lk-slip button").map((b) => b.textContent)).not.toContain(L.notes.keepThis);
  expect($(".lk-slip")!.contains(document.activeElement)).toBe(true);
  vi.restoreAllMocks();
});

test("Edit both: not shared unless chosen, the typed text stays through the question and a refusal, Escape asks first", async () => {
  await opened(TWO);
  await press(L.notes.editBoth);
  await answer("links_note_start", { kept: "i3", widens: true, into: { ...units, seenBy: by("relevant", "Study", "Lab") }, from: plan, gained: plan.seenBy });
  const field = $("textarea") as HTMLTextAreaElement;
  expect(field.value).toBe("Metric.");
  expect(document.activeElement).toBe(field);
  expect(($(".lk-slip select") as HTMLSelectElement).value).toBe("not");
  expect($(".lk-form [aria-live]")!.textContent).toBe(L.notes.only("Units", "Plan⟨U+202E⟩", by("relevant", "Lab")));
  await type("Metric. Read.");
  await esc();
  expect($(".lk-discard")!.textContent).toBe(L.discardAsk);
  expect(document.activeElement!.textContent).toBe(L.keepEditing);
  await esc();
  expect(document.activeElement).toBe($("textarea"));
  await press(L.notes.save);
  expect(sentFor("links_note_view").ask).toEqual({ do: "edit", kept: "i3", text: "Metric. Read.", keepAccess: false });
  await answer("links_note_view", { ...kept, ticket: 9, text: "Metric. Read.", unshare: true, after: [], lost: plan.seenBy });
  expect($(".lk-slip h3")!.textContent).toBe("Save the new text and delete “Plan⟨U+202E⟩”?");
  expect($(".lk-slip")!.textContent).toContain("Can no longer read “Units”: Study.");
  expect($(".lk-slip")!.textContent).toContain("Who sees it: no bot");
  await esc();
  expect(($("textarea") as HTMLTextAreaElement).value).toBe("Metric. Read.");
  expect(document.activeElement!.textContent).toBe(L.notes.save);
  await press(L.notes.save);
  await answer("links_note_view", { ...kept, ticket: 10, text: "Metric. Read." });
  later();
  await click(button(L.notes.saveDelete));
  await answer("links_note_apply", { kind: "links_changed", message: "i3" }, true);
  expect($(".lk-slip [role=alert]")!.textContent).toBe(L.lost("edited", "note", "Units"));
  expect(($("textarea") as HTMLTextAreaElement).value).toBe("Metric. Read.");
  expect(document.activeElement!.textContent).toBe(L.notes.copy);
  expect($(".lk-slip")!.textContent).not.toContain(L.willDelete);
  // not copied yet: neither Close nor Escape throws the text away without asking, also when copying fails
  const write = vi.spyOn(navigator.clipboard, "writeText").mockRejectedValueOnce(new Error("denied")).mockResolvedValue();
  await press(L.notes.copy);
  expect(document.activeElement!.textContent).toBe(T.copy.failed);
  await press(L.notes.close);
  expect($(".lk-discard")!.textContent).toBe(L.discardAsk);
  await press(L.keepEditing);
  expect(document.activeElement!.textContent).toBe(T.copy.failed);
  await esc();
  expect($(".lk-discard")!.textContent).toBe(L.discardAsk);
  await esc();
  await press(T.copy.failed);
  expect(write).toHaveBeenLastCalledWith("Metric. Read.");
  await press(L.notes.copied);
  await press(L.notes.close);
  expect($("textarea")).toBeNull();
  expect($(".lk-slip")!.contains(document.activeElement)).toBe(true);
  vi.restoreAllMocks();
});

test("a list of readers gives names, and the engine only where it says something", () => {
  const on = (name: string, engine: string, level: "always" | "relevant" | null = "relevant") => ({ agent: name === "Default" ? "default" : name, name, engine, level });
  const seen = (...all: ReturnType<typeof on>[]) => L.notes.seen(all).replace("Who sees it: ", "");
  expect(seen(on("Default", "codex"), on("Default", "claude"), on("Helper", "claude"))).toBe("Default and Helper");
  expect(seen(on("Default", "claude"), on("Helper", "codex", null))).toBe("Default in Claude chats and Helper");
  expect(seen(on("Default", "codex", "always"), on("Default", "claude"))).toBe("Default in Codex chats (always) and Default in Claude chats");
  expect(seen(on("Default", "codex", "always"), on("Default", "claude", "always"), on("Helper", "codex", "always"))).toBe("Default (always) and Helper (always)");
  // who newly reads: the engine after every name
  expect(L.notes.gained("Units", [on("Default", "codex"), on("Default", "claude"), on("Helper", "claude"), on("Lab", "codex", "always")]))
    .toBe("Will newly read the text of “Units”: Default (Codex and Claude), Helper (Claude) and Lab (Codex, always).");
});

test("an answer that comes after its card was closed is not shown, and a second press asks nothing more", async () => {
  await opened(TWO);
  await press(L.notes.keepThis);
  await press(L.notes.keepThis);
  expect(asked.map((a) => a.cmd)).toEqual(["links_note_view"]);
  await press(L.back);
  await click($(".lk-chip"));
  await answer("links_note_view", kept);
  expect($(".lk-slip h3")?.textContent ?? "").not.toContain("Delete");
  await press(L.notes.keepThis);
  expect(asked.map((a) => a.cmd)).toEqual(["links_note_view"]);
});

test("a save that can never work says why and where to fix it, and the typed text stays", async () => {
  await opened(TWO);
  await press(L.notes.editBoth);
  await answer("links_note_start", { kept: "i3", widens: false, into: units, from: plan, gained: [] });
  await type("Typed.");
  for (const [kind, why, words] of [
    ["note_secret_detected", "text", N.fieldError.note_secret_detected.text],
    ["note_too_big", undefined, L.notes.tooBig],
    ["note_invalid", undefined, N.error.note_invalid],
    // only the text can be changed in this form
    ...["note_secret_detected", "note_invalid"].flatMap((kind) => ["title", "folder", "tags"].map((why) => [kind, why, L.notes.fixInNotes[kind][why]])),
  ]) {
    await press(L.notes.save);
    await answer("links_note_view", { kind, why, message: "" }, true);
    expect($(".lk-slip [role=alert]")!.textContent).toBe(words);
    expect(($("textarea") as HTMLTextAreaElement).value).toBe("Typed.");
  }
});

for (const [how, leave] of [
  ["its card was closed", () => click($$("[role=tab]").find((t) => t.textContent!.startsWith(L.tabs.conflict))!)],
  ["the page was left", () => act(async () => root.render(<div />))],
] as const) {
  test(`a question is not asked again after ${how}`, async () => {
    await opened(TWO);
    await press(L.notes.keepThis);
    await answer("links_note_view", kept);
    later();
    await click(button(L.notes.delete));
    await leave();
    await answer("links_note_apply", { kind: "links_confirm", message: "" }, true);
    expect(asked.map((a) => a.cmd)).not.toContain("links_note_view");
    vi.restoreAllMocks();
  });
}

test("Cancel while the yes is on its way: a new question is not asked, nothing more is written, and the form says why", async () => {
  await opened(TWO);
  await press(L.notes.editBoth);
  await answer("links_note_start", { kept: "i3", widens: false, into: units, from: plan, gained: [] });
  await type("Typed.");
  await press(L.notes.save);
  await answer("links_note_view", { ...kept, text: "Typed." });
  later();
  await click(button(L.notes.saveDelete));
  await press(L.cancel);
  await answer("links_note_apply", { kind: "links_confirm", message: "" }, true);
  expect(asked).toEqual([]);
  expect($(".lk-slip [role=alert]")!.textContent).toBe(L.notes.moved);
  expect(($("textarea") as HTMLTextAreaElement).value).toBe("Typed.");
  expect($(".lk-did")).toBeNull();
  // the form goes on working: Save asks again
  await press(L.notes.save);
  expect(asked.map((a) => a.cmd)).toEqual(["links_note_view"]);
  vi.restoreAllMocks();
});

test("a card closed while the yes is on its way says why when it is opened again", async () => {
  await opened(TWO);
  await press(L.notes.keepThis);
  await answer("links_note_view", kept);
  later();
  await click(button(L.notes.delete));
  await press(L.cancel);
  await press(L.back);
  await answer("links_note_apply", { kind: "links_confirm", message: "" }, true);
  await click($(".lk-chip"));
  expect(asked).toEqual([]);
  expect($(".lk-slip [role=alert]")!.textContent).toBe(L.notes.moved);
  vi.restoreAllMocks();
});

test("the question says who newly reads, what stops being shared and what goes with the file; a new one waits again", async () => {
  await opened(TWO);
  await press(L.notes.keepThis);
  await answer("links_note_view", { ...kept, gone: { ...plan, more: false }, kept: { ...units, more: true }, text: "New.", gained: plan.seenBy, unshare: true, links: null });
  const says = () => $(".lk-says")!.textContent!;
  expect(says()).toContain(L.notes.gained("Plan⟨U+202E⟩", plan.seenBy));
  expect(says()).toContain(L.notes.unshared("Units"));
  expect(says()).toContain("Can’t count the notes that link to the deleted one.");
  expect($(".lk-slip")!.textContent).toContain(L.notes.moreKept);
  // a key held down does not press the yes
  const held = new KeyboardEvent("keydown", { key: "Enter", repeat: true, bubbles: true, cancelable: true });
  await act(async () => { button(L.notes.saveDelete).dispatchEvent(held); });
  expect(held.defaultPrevented).toBe(true);
  later();
  await click(button(L.notes.saveDelete));
  await answer("links_note_apply", { kind: "links_confirm", message: "" }, true);
  await answer("links_note_view", { ...kept, ticket: 8, links: 1 });
  expect(says()).toContain("1 note links to the deleted one. That link stops working.");
  asked = [];
  await click(button(L.notes.delete));
  expect(asked).toEqual([]);
  vi.restoreAllMocks();
});

test("hidden characters are written out, and an emoji stays whole", () => {
  expect(visible("a\u202eb\u00adc\u{e0041}d\u2028e\ufe0ff\tg\nh")).toBe("a⟨U+202E⟩b⟨U+00AD⟩c⟨U+E0041⟩d⟨U+2028⟩e⟨U+FE0F⟩f\tg\nh");
  expect(visible("👩‍💻 ❤️ 👍🏽")).toBe("👩‍💻 ❤️ 👍🏽");
});
