// S18 L3: the Notes page's state, keys and focus against a small in-memory stand-in for the Rust note_* commands.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import type { Api } from "../chat/chat.ts";
import { click, key, shell, type } from "../../lib/test/chat-harness.tsx";
import { newShelf, NotesPage, orderedNotesApi, SHELF_MAX, slotFor, type Shelf, SEARCH_DELAY } from "./NotesPage.tsx";
import { N as WORDS } from "../../copy/notes.ts";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

type N = { id: string; folder: string; title: string; tags: string[]; body: string; shared: boolean; rev: number };
const BODY_C = "Run [[Test commands]] and [[Nowhere]].\n\n[bad](javascript:alert(1)) [web](https://example.com/x)";
const seed = (): N[] => [
  { id: "a", folder: "Team rules", title: "Reply style", tags: [], body: "Answer briefly.", shared: true, rev: 1 },
  { id: "c", folder: "demo-app", title: "demo-app overview", tags: [], body: BODY_C, shared: false, rev: 1 },
  { id: "d", folder: "demo-app", title: "Test commands", tags: [], body: "npm test", shared: false, rev: 1 },
];
const BOT = { agent: "default", label: "Default" };

function backend(initial = seed()) {
  const calls: [string, Record<string, unknown>][] = [];
  const st = { notes: initial, rules: [] as { agent: string; kind: string; target: string; level: string }[], fail: new Map<string, unknown>(), unsafe: false, truncated: false, unread: false, linked: false, next: 100, gone: null as N | null };
  const summary = (n: N) => ({ id: n.id, folder: n.folder, title: n.title, tags: n.tags, size: n.body.length, rev: String(n.rev) });
  const level = (n: N) => st.rules.find((r) => r.kind === "folder" && r.target === n.folder)?.level;
  const item = (n: N) => ({ ...summary(n), shared: n.shared, flagged: false, seenBy: n.shared && level(n) ? [{ agent: "default", level: level(n) }] : [] });
  const api: Api = {
    listen: async () => () => {},
    invoke: async <T,>(cmd: string, args: Record<string, unknown> = {}): Promise<T> => {
      calls.push([cmd, args]);
      if (st.fail.has(cmd)) throw st.fail.get(cmd);
      const find = () => st.notes.find((n) => n.id === args.id)!;
      switch (cmd) {
        case "note_list": return { notes: st.notes.map(item), bots: [BOT], bytes: 1, limit: 1000, truncated: st.truncated, unread: st.unread, linked: st.linked, accessUnsafe: st.unsafe } as T;
        case "access_get": return { bots: [BOT], rules: st.rules, accessUnsafe: st.unsafe } as T;
        case "note_get": return { ...item(find()), body: find().body } as T;
        case "note_backlinks": return { linked: [], mentions: [] } as T;
        case "note_search": return st.notes.filter((n) => (n.title + n.body).toLowerCase().includes(String(args.query).toLowerCase())).map((n) => ({ note: summary(n), snippet: n.body.slice(0, 20) })) as T;
        case "note_create": {
          const n: N = { id: `n${st.next++}`, folder: String(args.folder), title: String(args.title), tags: [], body: String(args.body), shared: false, rev: 1 };
          st.notes.push(n);
          return summary(n) as T;
        }
        case "note_update": {
          const n = find();
          if (String(n.rev) !== args.baseRev) throw { kind: "note_conflict", message: "x" };
          Object.assign(n, { title: args.title, body: args.body, rev: n.rev + 1 });
          return summary(n) as T;
        }
        case "note_delete": { const n = find(); st.notes = st.notes.filter((x) => x !== n); st.gone = n; return summary(n) as T; }
        case "note_restore": {
          if (!st.gone || st.gone.id !== args.id) throw { kind: "note_not_found", message: "x" };
          const n: N = { ...st.gone, id: `n${st.next++}`, shared: false };
          st.gone = null;
          st.notes.push(n);
          return summary(n) as T;
        }
        case "note_share": { find().shared = args.shared as boolean; return item(find()) as T; }
        case "access_set": {
          st.rules = st.rules.filter((r) => !(r.target === args.target && r.agent === args.agent));
          if (args.level !== "never") st.rules.push({ agent: String(args.agent), kind: "folder", target: String(args.target), level: String(args.level) });
          return { bots: [BOT], rules: st.rules, accessUnsafe: false } as T;
        }
        case "access_preview": return { always: [], relevant: [] } as T;
        default: return undefined as T;
      }
    },
  };
  return { api, calls, st, count: (cmd: string) => calls.filter(([c]) => c === cmd).length, last: (cmd: string) => calls.filter(([c]) => c === cmd).at(-1)?.[1] };
}

let root: Root;
let host: HTMLDivElement;
let closed: boolean[];
const $ = <T extends Element = HTMLElement>(sel: string) => host.querySelector<T>(sel);
const $$ = (sel: string) => [...host.querySelectorAll<HTMLElement>(sel)];
const btn = (label: string) => $$("button").find((b) => b.textContent === label || b.getAttribute("aria-label") === label) ?? null;
const flush = async () => { for (let i = 0; i < 4; i++) await act(async () => {}); };
async function mount(api: Api, shelf?: Shelf) {
  await act(async () => root.render(<NotesPage api={api} behind={false} onClose={(r) => void closed.push(r)} shelf={shelf} />));
  await flush();
}
async function open(title: string) {
  await click($$(".nrow").find((b) => b.querySelector(".t")?.textContent === title) ?? null);
  await flush();
}
async function field(el: HTMLInputElement, value: string) {
  const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
  await act(async () => { set.call(el, value); el.dispatchEvent(new Event("input", { bubbles: true })); });
}

beforeEach(() => {
  closed = [];
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
});
afterEach(async () => {
  await act(async () => root.unmount());
  host.remove();
  vi.useRealTimers();
});

describe("the list and a note", () => {
  test("lists notes by category and opens one with its text, [[links]] and the not-shared banner", async () => {
    const b = backend();
    await mount(b.api);
    expect($$(".cat .g-name").map((e) => e.textContent)).toEqual(["Team rules", "demo-app"].sort((x, y) => x.localeCompare(y)));
    await open("demo-app overview");
    expect($("h2")!.textContent).toBe("demo-app overview");
    expect($(".note-body button.wl")!.textContent).toBe("Test commands");
    expect($(".note-body .wl.missing")!.textContent).toBe("Nowhere");
    expect($(".note-banner")!.textContent).toContain("No bot sees this note yet");
    expect(b.last("note_get")).toEqual({ id: "c" });
  });

  // detail 0 is a click made by Enter or Space
  for (const [from, title, label] of [["the category's row", "", WORDS.whoSees("demo-app")], ["an open note", "Reply style", WORDS.whoSeesIt], ["the not-shared banner", "demo-app overview", WORDS.unshared.choose]] as const) {
    test(`Who sees, opened from ${from}: the ring shows for the keyboard, not for the mouse`, async () => {
      for (const [detail, ring] of [[0, "on"], [1, "off"]] as const) {
        await mount(backend().api);
        if (title) await open(title);
        await act(async () => { btn(label)!.dispatchEvent(new MouseEvent("click", { bubbles: true, detail })); });
        await flush();
        expect(document.activeElement).toBe($(".nv h2"));
        expect($(".nv h2")!.dataset.ring).toBe(ring);
        await act(async () => root.unmount());
        root = createRoot(host);
      }
    });
  }

  test("a [[link]] opens that note in the app; a shared note says who sees it", async () => {
    const b = backend();
    b.st.rules.push({ agent: "default", kind: "folder", target: "Team rules", level: "always" });
    await mount(b.api);
    await open("demo-app overview");
    await click($(".note-body button.wl"));
    await flush();
    expect($("h2")!.textContent).toBe("Test commands");
    await open("Reply style");
    expect($(".seen")!.textContent).toContain("Default · always");
    expect($(".note-banner")).toBeNull();
  });

  test("a link that runs code is shown dead; a web link asks, then opens only on Open", async () => {
    const b = backend();
    await mount(b.api);
    await open("demo-app overview");
    expect($(".note-body .unsafe")!.textContent).toBe("bad");
    expect($$(".note-body a").map((a) => a.textContent)).toEqual(["web"]);
    await click($(".note-body a"));
    expect(b.count("plugin:opener|open_url")).toBe(0);
    expect($$(".note-banner").at(-1)!.textContent).toContain("https://example.com/x");
    await click(btn("Cancel"));
    expect(b.count("plugin:opener|open_url")).toBe(0);
    await click($(".note-body a"));
    await click(btn("Open"));
    expect(b.last("plugin:opener|open_url")).toEqual({ url: "https://example.com/x" });
  });

  test("the notes can't be read: a load error with Try again, then the list", async () => {
    const b = backend();
    b.st.fail.set("note_list", { kind: "notes_unavailable", message: "x" });
    await mount(b.api);
    expect($(".err")!.textContent).toContain("Couldn’t open your notes");
    b.st.fail.delete("note_list");
    await click(btn("Try again"));
    await flush();
    expect($$(".nrow")).toHaveLength(3);
  });

  test("no notes: the empty page; New note opens the editor", async () => {
    const b = backend([]);
    await mount(b.api);
    expect($(".notes-empty h2")!.textContent).toBe("No notes yet");
    await click($(".notes-empty .act"));
    expect($("textarea")).not.toBeNull();
    expect($<HTMLInputElement>(".ed-folder")!.value).toBe("Notes");
  });

  test("a refused access file is said on the page", async () => {
    const b = backend();
    b.st.unsafe = true;
    await mount(b.api);
    expect($(".nl .note-banner.bad")!.textContent).toContain("can’t be read");
  });

  test("a cut list says both causes: too many notes, or a folder nested more than 8 levels deep", async () => {
    const b = backend();
    b.st.truncated = true;
    await mount(b.api);
    const said = $(".nl .note-banner")!.textContent!;
    expect(said).toContain("holds more than this page reads");
    expect(said).toContain("nested more than 8 levels deep");
  });
});

describe("search", () => {
  test("waits for typing to pause, sends the trimmed words once, says when nothing matches", async () => {
    vi.useFakeTimers();
    const b = backend();
    await mount(b.api);
    const box = $<HTMLInputElement>('input[type="search"]')!;
    await field(box, " te");
    await field(box, " test ");
    expect(b.count("note_search")).toBe(0);
    await act(async () => void vi.advanceTimersByTime(SEARCH_DELAY + 20));
    await flush();
    expect(b.count("note_search")).toBe(1);
    expect(b.last("note_search")).toEqual({ query: "test" });
    expect($$(".nrow.hit .t").map((e) => e.textContent)).toContain("Test commands");
    await field(box, "kubernetes");
    await act(async () => void vi.advanceTimersByTime(SEARCH_DELAY + 20));
    await flush();
    expect($(".nl-note")!.textContent).toContain("kubernetes");
    await field(box, "");
    expect($$(".cat")).not.toHaveLength(0);
  });

  test("Esc in a filled search box clears it and does not close the page", async () => {
    const b = backend();
    await mount(b.api);
    const box = $<HTMLInputElement>('input[type="search"]')!;
    await field(box, "x");
    await key(box, { key: "Escape" });
    expect(box.value).toBe("");
    expect(closed).toEqual([]);
    await key(box, { key: "Escape" });
    expect(closed).toEqual([true]);
  });
});

describe("writing", () => {
  test("a new note goes in the Category field's category, then shows, hidden from every bot", async () => {
    const b = backend();
    await mount(b.api);
    await click(btn("New note"));
    expect($<HTMLInputElement>(".ed-folder")!.value).toBe("demo-app"); // the first category in the list
    await field($<HTMLInputElement>(".ed-folder")!, "demo-app");
    await field($<HTMLInputElement>(".ed-title")!, "Release checklist");
    await type($<HTMLTextAreaElement>("textarea")!, "1. Test\n2. Ship");
    await click(btn("Save"));
    await flush();
    expect(b.last("note_create")).toEqual({ folder: "demo-app", title: "Release checklist", tags: [], body: "1. Test\n2. Ship" });
    expect($("h2")!.textContent).toBe("Release checklist");
    expect($(".note-banner")!.textContent).toContain("No bot sees this note yet");
  });

  test("a vault still being read, and a folder too big or too deep, are said with their cause", async () => {
    const b = backend();
    b.st.fail.set("note_list", { kind: "note_indexing", message: "x" });
    await mount(b.api);
    expect($(".err")!.textContent).toContain("Your notes are still being read. Try again in a moment.");
    b.st.fail.delete("note_list");
    await click(btn("Try again"));
    await flush();
    await open("Test commands");
    await click(btn("Edit"));
    b.st.fail.set("note_update", { kind: "note_truncated", message: "SECRET english" });
    await click(btn("Save"));
    await flush();
    const said = $(".note-banner.bad")!.textContent!;
    expect(said).toContain("too big, or a folder in it is nested more than 8 levels deep");
    // the note that was left out of the list is not gone
    expect(said).toContain("Their files are still on disk.");
    expect(said).not.toContain("SECRET english");
    expect(said).not.toContain("can’t be written right now"); // not the generic words
  });

  test("a note whose file Thoth can’t use is not called deleted, and the typed text stays", async () => {
    const b = backend();
    await mount(b.api);
    await open("Test commands");
    await click(btn("Edit"));
    await type($<HTMLTextAreaElement>("textarea")!, "typed and not yet saved");
    b.st.fail.set("note_update", { kind: "note_unreadable", message: "SECRET english" });
    await click(btn("Save"));
    await flush();
    const said = $(".note-banner.bad")!.textContent!;
    expect(said).toContain("Thoth can’t use this note’s file. It’s still on disk, but there may be two copies of it, or it may be over 128 KB or damaged. Fix it in the Notes folder, then try again.");
    expect(said).not.toContain("deleted");
    expect(said).not.toContain("SECRET english");
    expect($<HTMLTextAreaElement>("textarea")!.value).toBe("typed and not yet saved");
  });

  test("a note that looks like a secret is not saved: said under the text, the text stays", async () => {
    const b = backend();
    await mount(b.api);
    await open("Test commands");
    await click(btn("Edit"));
    await type($<HTMLTextAreaElement>("textarea")!, "token sample-not-a-real-token-0000");
    b.st.fail.set("note_update", { kind: "note_secret_detected", message: "SECRET english", why: "text" });
    await click(btn("Save"));
    await flush();
    expect($(".field-err")!.textContent).toContain("looks like a key or token");
    expect($(".field-err")!.textContent).not.toContain("SECRET english");
    expect($<HTMLTextAreaElement>("textarea")!.value).toBe("token sample-not-a-real-token-0000");
  });

  test.each([
    ["note_secret_detected", "folder", ".ed-folder", "Category"],
    ["note_secret_detected", "title", ".ed-title", "Title"],
    ["note_secret_detected", "text", "textarea", "Note text"],
    ["note_invalid", "folder", ".ed-folder", "Category"],
    ["note_invalid", "title", ".ed-title", "Title"],
    ["note_invalid", "text", "textarea", "Note text"],
  ])("%s in the %s: that box alone is marked and focused, the words name it, everything typed stays", async (kind, why, sel, name) => {
    const b = backend();
    await mount(b.api);
    await click(btn("New note"));
    const key = `ghp_${"Ab12".repeat(9)}`;
    await field($<HTMLInputElement>(".ed-folder")!, `Work/${key}`);
    await field($<HTMLInputElement>(".ed-title")!, "Deploy steps");
    await type($<HTMLTextAreaElement>("textarea")!, "Made-up text");
    b.st.fail.set("note_create", { kind, message: "SECRET english", why });
    await click(btn("Save"));
    await flush();
    expect($$("[aria-invalid=true]")).toEqual([$(sel)]);
    expect(document.activeElement).toBe($(sel));
    const said = $(".field-err")!;
    expect($(sel)!.getAttribute("aria-describedby")).toBe(said.id);
    expect(said.textContent).toContain(name);
    expect(said.textContent).not.toContain("ghp_");
    expect(said.textContent).not.toContain("SECRET english");
    expect($(".note-banner.bad")).toBeNull();
    expect([$<HTMLInputElement>(".ed-folder")!.value, $<HTMLInputElement>(".ed-title")!.value, $<HTMLTextAreaElement>("textarea")!.value]).toEqual([`Work/${key}`, "Deploy steps", "Made-up text"]);
    // the next refused Save takes focus back to the box
    $<HTMLButtonElement>(".bar2 .act:not(.quiet)")!.focus();
    await click(btn("Save"));
    await flush();
    expect(document.activeElement).toBe($(sel));
  });

  test("a refused tag has no box to mark: the banner says the tags and what to do", async () => {
    const b = backend();
    await mount(b.api);
    await open("Test commands");
    await click(btn("Edit"));
    b.st.fail.set("note_update", { kind: "note_secret_detected", message: "SECRET english", why: "tags" });
    await click(btn("Save"));
    await flush();
    expect($$("[aria-invalid=true]")).toEqual([]);
    expect($(".note-banner.bad")!.textContent).toContain("A tag on this note looks like a key or token");
    expect($(".field-err")).toBeNull();
    expect(btn("Try again")).toBeNull(); // the same tags would be sent again
  });

  test("a folder with an empty level is told that this is why", async () => {
    const b = backend();
    await mount(b.api);
    await click(btn("New note"));
    b.st.fail.set("note_create", { kind: "note_invalid", message: "x", why: "folder" });
    await click(btn("Save"));
    await flush();
    expect($(".field-err")!.textContent).toContain("no empty level");
  });

  test.each([
    ["note_secret_detected", "title", "its Title looks like a key or token"],
    ["note_secret_detected", "folder", "it uses this note’s Category, which looks like a key or token"],
    ["note_invalid", "folder", "it uses this note’s Category, which can’t be used"],
    ["note_invalid", "title", "its Title isn’t allowed"],
  ])("a [[ new note refused (%s, %s): the page banner says so, no box of the note being edited is marked", async (kind, why, said) => {
    const b = backend();
    await mount(b.api);
    await open("Test commands");
    await click(btn("Edit"));
    await type($<HTMLTextAreaElement>("textarea")!, "see [[sample-made-up-name");
    b.st.fail.set("note_create", { kind, message: "SECRET english", why });
    await click($$("[role=option]").find((o) => o.textContent!.startsWith("New note"))!);
    await flush();
    expect($(".note-banner.bad")!.textContent).toBe(`The linked note wasn’t created: ${said}.Dismiss`);
    expect($$(".note-banner.bad")).toHaveLength(1);
    expect($$("[aria-invalid=true]")).toEqual([]);
    expect($(".field-err")).toBeNull();
    expect(btn("Try again")).toBeNull(); // it would save the note being edited, not make the other one
    expect($<HTMLTextAreaElement>("textarea")!.value).toBe("see [[sample-made-up-name");
    expect(b.count("note_update")).toBe(0);
    // saving the note itself takes the old line away
    await click(btn("Save"));
    await flush();
    expect($(".note-banner.bad")).toBeNull();
  });

  test("Create on a [[link]] to a note not written yet: a refusal names the field", async () => {
    const b = backend();
    b.st.notes.find((n) => n.id === "d")!.body = "see [[sample-made-up-name]]";
    await mount(b.api);
    await open("Test commands");
    b.st.fail.set("note_create", { kind: "note_secret_detected", message: "SECRET english", why: "title" });
    await click(btn("Create"));
    await flush();
    expect($(".note-banner.bad")!.textContent).toBe("The linked note wasn’t created: its Title looks like a key or token.Dismiss");
  });

  test.each([
    ["the editor’s Cancel", true, () => btn("Cancel")],
    ["New note", false, () => btn("New note")],
    ["Edit", false, () => btn("Edit")],
    ["back to the list", false, () => btn(WORDS.back)],
    ["Delete note", false, async () => { await click(btn("More for this note")); return btn("Delete note"); }],
  ])("a refusal banner does not follow the owner: %s puts it away", async (_, editing, way) => {
    const b = backend();
    b.st.notes.find((n) => n.id === "d")!.body = "see [[sample-made-up-name]]";
    await mount(b.api);
    await open("Test commands");
    b.st.fail.set("note_create", { kind: "note_secret_detected", message: "x", why: "title" });
    if (editing) {
      await click(btn("Edit"));
      await type($<HTMLTextAreaElement>("textarea")!, "see [[sample-made-up-name");
      await click($$("[role=option]").find((o) => o.textContent!.startsWith("New note"))!);
    } else await click(btn("Create"));
    await flush();
    expect($(".note-banner.bad")).not.toBeNull();
    await click(await way());
    await flush();
    expect($(".note-banner.bad")).toBeNull();
  });

  test("Undo that fails says so and can be tried again; a second press while it runs sends nothing", async () => {
    const b = backend();
    await mount(b.api);
    await open("Test commands");
    await click(btn("More for this note"));
    await click(btn("Delete note"));
    await flush();
    b.st.fail.set("note_restore", { kind: "note_io", message: "SECRET english" });
    await click(btn("Undo"));
    await flush();
    expect($(".note-banner.bad")!.textContent).toBe("The note wasn’t restored. Try Undo again before you open anything else.Dismiss");
    b.st.fail.delete("note_restore");
    await act(async () => { const u = btn("Undo")!; u.click(); u.click(); });
    await flush();
    expect(b.count("note_restore")).toBe(2); // the failed one and one more
    expect($(".note-banner.bad")).toBeNull();
    expect($("h2")!.textContent).toBe("Test commands");
  });

  test("a save over a changed note says so and offers no Try again; an other failure offers it", async () => {
    const b = backend();
    await mount(b.api);
    await open("Test commands");
    await click(btn("Edit"));
    b.st.notes.find((n) => n.id === "d")!.rev = 5; // changed somewhere else
    await click(btn("Save"));
    await flush();
    expect($(".note-banner.bad")!.textContent).toContain("changed somewhere else");
    expect(btn("Try again")).toBeNull();
    b.st.fail.set("note_update", { kind: "note_io", message: "x" });
    await click(btn("Save"));
    await flush();
    expect(btn("Try again")).not.toBeNull();
  });

  test("Esc inside the editor never closes the page; Cmd+Enter saves", async () => {
    const b = backend();
    await mount(b.api);
    await open("Test commands");
    await click(btn("Edit"));
    await key($<HTMLTextAreaElement>("textarea")!, { key: "Escape" });
    expect(closed).toEqual([]);
    expect($("textarea")).not.toBeNull();
    await key($<HTMLTextAreaElement>("textarea")!, { key: "Enter", metaKey: true });
    await flush();
    expect(b.count("note_update")).toBe(1);
  });

  test("[[ opens the picker; the arrow keys and Enter link a note; Esc closes only the picker", async () => {
    const b = backend();
    await mount(b.api);
    await click(btn("New note"));
    const box = $<HTMLTextAreaElement>("textarea")!;
    await type(box, "See [[te");
    expect($("[role=listbox]")).not.toBeNull();
    expect($$("[role=option]").map((o) => o.querySelector(".t")?.textContent)).toContain("Test commands");
    await key(box, { key: "Escape" });
    expect($("[role=listbox]")).toBeNull();
    expect(closed).toEqual([]);
    await type(box, "See [[te ");
    await type(box, "See [[te");
    expect($("[role=listbox]")).not.toBeNull();
    expect($$("[role=option]").map((o) => o.getAttribute("aria-selected"))).toEqual(["true", "false"]); // Test commands, New note
    await key(box, { key: "ArrowDown" });
    await key(box, { key: "ArrowUp" });
    await key(box, { key: "Enter" });
    expect(box.value).toBe("See [[Test commands]]");
    expect($("[role=listbox]")).toBeNull();
  });

  test("New note in the picker writes an empty note first, then links it", async () => {
    const b = backend();
    await mount(b.api);
    await click(btn("New note"));
    await field($<HTMLInputElement>(".ed-folder")!, "demo-app");
    const box = $<HTMLTextAreaElement>("textarea")!;
    await type(box, "[[Brand new");
    await click($$("[role=option]").at(-1)!);
    await flush();
    expect(b.last("note_create")).toEqual({ folder: "demo-app", title: "Brand new", tags: [], body: "" });
    expect(box.value).toBe("[[Brand new]]");
  });
});

describe("a draft is not lost, the picker's Enter, Cancel's focus (#176)", () => {
  test("Enter after the list got shorter links the row that is there, and never writes an empty note", async () => {
    const b = backend();
    await mount(b.api);
    await click(btn("New note"));
    const box = $<HTMLTextAreaElement>("textarea")!;
    await type(box, "[[");
    const rows = $$("[role=option]").length;
    expect(rows).toBeGreaterThan(1);
    for (let i = 1; i < rows; i++) await key(box, { key: "ArrowDown" }); // the last row
    await type(box, "[[Test commands");
    const now = $$("[role=option]").length;
    expect(now).toBeLessThan(rows);
    expect($$("[role=option]").filter((o) => o.getAttribute("aria-selected") === "true")).toHaveLength(1);
    await key(box, { key: "Enter" });
    await flush();
    expect(b.count("note_create")).toBe(0);
    expect(box.value).toBe("[[Test commands]]");
  });

  test("Cancel keeps what was written: New note brings it back, and nothing is asked", async () => {
    const b = backend();
    await mount(b.api);
    await click(btn("New note"));
    await type($<HTMLTextAreaElement>("textarea")!, "half a thought");
    await click(btn("Cancel"));
    expect($("textarea")).toBeNull();
    expect($(".note-banner")).toBeNull();
    expect(b.count("note_create")).toBe(0);
    await click(btn("New note"));
    expect($<HTMLTextAreaElement>("textarea")!.value).toBe("half a thought");
  });

  test("a new note with nothing in it is not kept", async () => {
    const b = backend();
    await mount(b.api);
    await click(btn("New note"));
    await click(btn("Cancel"));
    await click(btn("New note"));
    expect($<HTMLTextAreaElement>("textarea")!.value).toBe("");
  });

  test("opening another note with changes keeps them: the note's Edit brings the text back", async () => {
    const b = backend();
    await mount(b.api);
    await open("demo-app overview");
    await click(btn("Edit"));
    const box = $<HTMLTextAreaElement>("textarea")!;
    await type(box, box.value + " plus mine");
    const mine = box.value;
    await open("Test commands");
    expect($("textarea")).toBeNull();
    expect($(".nv h2")!.textContent).toBe("Test commands");
    await open("demo-app overview");
    await click(btn("Edit"));
    expect($<HTMLTextAreaElement>("textarea")!.value).toBe(mine);
  });

  test("a saved note's kept draft is gone", async () => {
    const b = backend();
    const shelf = newShelf();
    await mount(b.api, shelf);
    await click(btn("New note"));
    await field($<HTMLInputElement>(".ed-title")!, "Fresh");
    await type($<HTMLTextAreaElement>("textarea")!, "body");
    await click(btn("Save"));
    await flush();
    expect(b.count("note_create")).toBe(1);
    expect(shelf.drafts.size).toBe(0);
  });

  test("closing the page with a draft keeps it for the next time the page opens", async () => {
    const b = backend();
    const shelf = newShelf();
    await mount(b.api, shelf);
    await click(btn("New note"));
    await type($<HTMLTextAreaElement>("textarea")!, "not done yet");
    await act(async () => root.render(<div />));
    await mount(b.api, shelf);
    expect($<HTMLTextAreaElement>("textarea")!.value).toBe("not done yet");
    expect(shelf.open).toBeNull();
  });

  /** The same backend, but a note_create waits until `release()` and then answers (or fails when `fail` is set) */
  function slow(b: ReturnType<typeof backend>) {
    let release!: () => void;
    const gate = new Promise<void>((r) => { release = r; });
    let fail = false;
    const api: Api = {
      listen: b.api.listen,
      invoke: async <T,>(cmd: string, args: Record<string, unknown> = {}): Promise<T> => {
        if (cmd !== "note_create") return b.api.invoke<T>(cmd, args);
        await gate;
        if (fail) throw { kind: "notes_unavailable", message: "x" };
        return b.api.invoke<T>(cmd, args);
      },
    };
    return { api, release: () => release(), failIt: () => { fail = true; } };
  }

  test("the page closes while a new note saves: the draft does not come back, and is not saved twice", async () => {
    const b = backend();
    const s = slow(b);
    const shelf = newShelf();
    await mount(s.api, shelf);
    await click(btn("New note"));
    await field($<HTMLInputElement>(".ed-title")!, "Once");
    await type($<HTMLTextAreaElement>("textarea")!, "body");
    await click(btn("Save")); // waits
    await act(async () => root.render(<div />)); // the page closes
    expect(shelf.drafts.size).toBe(0);
    expect(shelf.open).toBeNull();
    await mount(s.api, shelf); // opened again while the save is still on its way
    expect($("textarea")).toBeNull();
    await act(async () => { s.release(); });
    await flush();
    expect(b.count("note_create")).toBe(1);
    expect(shelf.drafts.size).toBe(0);
    await act(async () => root.render(<div />));
    await mount(s.api, shelf);
    expect($("textarea")).toBeNull();
    await click(btn("New note"));
    expect($<HTMLTextAreaElement>("textarea")!.value).toBe("");
    expect(b.count("note_create")).toBe(1);
  });

  test("the page closes while a note saves and the save fails: the text is put away, once", async () => {
    const b = backend();
    const s = slow(b);
    const shelf = newShelf();
    await mount(s.api, shelf);
    await click(btn("New note"));
    await type($<HTMLTextAreaElement>("textarea")!, "keep me");
    await click(btn("Save"));
    await act(async () => root.render(<div />));
    s.failIt();
    await act(async () => { s.release(); });
    await flush();
    expect(shelf.drafts.get("")?.text).toBe("keep me");
    expect(shelf.open).toBeNull(); // it does not open by itself: it is there for New note
    await mount(s.api, shelf);
    expect($("textarea")).toBeNull();
    await click(btn("New note"));
    expect($<HTMLTextAreaElement>("textarea")!.value).toBe("keep me");
    expect(shelf.drafts.size).toBe(0);
  });

  test("a new note that came back from the shelf saves once, then is gone", async () => {
    const b = backend();
    const shelf = newShelf();
    await mount(b.api, shelf);
    await click(btn("New note"));
    await field($<HTMLInputElement>(".ed-title")!, "Back");
    await type($<HTMLTextAreaElement>("textarea")!, "again");
    await click(btn("Cancel"));
    await click(btn("New note"));
    expect($<HTMLTextAreaElement>("textarea")!.value).toBe("again");
    await click(btn("Save"));
    await flush();
    expect(b.count("note_create")).toBe(1);
    expect(shelf.drafts.size).toBe(0);
    await click(btn("New note"));
    expect($<HTMLTextAreaElement>("textarea")!.value).toBe("");
  });

  test("a kept new note stays kept when a note is made from a [[missing link]] and the owner comes back", async () => {
    const b = backend();
    const shelf = newShelf();
    await mount(b.api, shelf);
    await click(btn("New note"));
    await type($<HTMLTextAreaElement>("textarea")!, "first draft");
    await click(btn("Cancel"));
    await open("demo-app overview");
    await click($(".note-body button.inline"));
    await flush();
    expect(b.last("note_create")).toMatchObject({ title: "Nowhere", body: "" });
    expect($("h2")!.textContent).toBe("Nowhere");
    expect(shelf.drafts.get("")?.text).toBe("first draft");
    await click(btn("New note"));
    expect($<HTMLTextAreaElement>("textarea")!.value).toBe("first draft");
  });

  test("each kind of draft has its own place on the shelf", () => {
    expect(slotFor("c", "demo-app overview")).toBe("c"); // a note being edited: its id, whatever its title
    expect(slotFor(null, "")).toBe(""); // a new note
    expect(slotFor(null, "Nowhere")).toBe("\0Nowhere"); // a new note that began from a title
    const all = [slotFor("c", "x"), slotFor(null, ""), slotFor(null, "c"), slotFor(null, "x")];
    expect(new Set(all).size).toBe(4); // a title never lands on an id or on the plain new note
  });

  test("a Save that ends after the page closed removes only its own draft from the shelf", async () => {
    const b = backend();
    const s = slow(b);
    const shelf = newShelf();
    await mount(s.api, shelf);
    await click(btn("New note"));
    await field($<HTMLInputElement>(".ed-title")!, "First");
    await click(btn("Save")); // waits
    await act(async () => root.render(<div />));
    await mount(b.api, shelf); // the page opens again and the owner starts another new note, then leaves it
    await click(btn("New note"));
    await type($<HTMLTextAreaElement>("textarea")!, "second draft");
    await click(btn("Cancel"));
    expect(shelf.drafts.get("")?.text).toBe("second draft");
    await act(async () => { s.release(); });
    await flush();
    expect(shelf.drafts.get("")?.text).toBe("second draft"); // the first save's end did not take it away
  });

  test("a Save that fails after the page closed does not push a newer draft off its place", async () => {
    const b = backend();
    const s = slow(b);
    const shelf = newShelf();
    await mount(s.api, shelf);
    await click(btn("New note"));
    await type($<HTMLTextAreaElement>("textarea")!, "older");
    await click(btn("Save"));
    await act(async () => root.render(<div />));
    await mount(b.api, shelf);
    await click(btn("New note"));
    await type($<HTMLTextAreaElement>("textarea")!, "newer");
    await click(btn("Cancel"));
    s.failIt();
    await act(async () => { s.release(); });
    await flush();
    expect(shelf.drafts.get("")?.text).toBe("newer");
    expect(shelf.drafts.size).toBe(1);
  });

  test("a note being edited and a new note are kept apart and both come back", async () => {
    const b = backend();
    await mount(b.api);
    await click(btn("New note"));
    await type($<HTMLTextAreaElement>("textarea")!, "new one");
    await click(btn("Cancel"));
    await open("demo-app overview");
    await click(btn("Edit"));
    const box = $<HTMLTextAreaElement>("textarea")!;
    await type(box, box.value + " edited");
    const edited = box.value;
    await click(btn("Cancel"));
    await click(btn("New note"));
    expect($<HTMLTextAreaElement>("textarea")!.value).toBe("new one");
    await click(btn("Cancel"));
    await click(btn("Edit"));
    expect($<HTMLTextAreaElement>("textarea")!.value).toBe(edited);
  });

  test("a draft nobody changed is not kept", async () => {
    const b = backend();
    const shelf = newShelf();
    await mount(b.api, shelf);
    await click(btn("New note"));
    await act(async () => root.render(<div />));
    expect(shelf.drafts.size).toBe(0);
    expect(shelf.open).toBeNull();
  });

  test("Cancel on the empty page puts the focus back on its New note button", async () => {
    const b = backend([]);
    await mount(b.api);
    await click($(".notes-empty .act"));
    await click(btn("Cancel"));
    await flush();
    expect(document.activeElement).toBe($(".notes-empty .act"));
  });
});

describe("the shelf has a most (#183 I5)", () => {
  /** drafts of notes that are not on the page, standing on the shelf as the owner left them */
  const fill = (shelf: Shelf, n: number, skip = "") => {
    for (let i = 0; i < n; i++) {
      const slot = `other-${i}`;
      if (slot !== skip) shelf.drafts.set(slot, { id: slot, rev: "1", folder: "f", title: `T${i}`, tags: [], text: `text ${i}`, slot, orig: "[]" } as never);
    }
  };
  const alert = () => $$(".note-banner.bad[role=alert]").map((e) => e.textContent);

  test("a draft with no place on a full shelf stays in the editor, says why, and nothing is dropped", async () => {
    const b = backend();
    const shelf = newShelf();
    fill(shelf, SHELF_MAX);
    const before = [...shelf.drafts.entries()];
    await mount(b.api, shelf);
    await click(btn("New note"));
    await type($<HTMLTextAreaElement>("textarea")!, "one too many");
    await click(btn("Cancel"));
    expect($<HTMLTextAreaElement>("textarea")!.value).toBe("one too many"); // still in the editor
    expect(alert()).toEqual([`${WORDS.shelfFull(SHELF_MAX)}${WORDS.discardChanges}`]);
    expect([...shelf.drafts.entries()]).toEqual(before); // the 20 are the same 20, in order; the new one is not among them
  });

  test("with room for one more, Cancel puts the draft away as before", async () => {
    const b = backend();
    const shelf = newShelf();
    fill(shelf, SHELF_MAX - 1);
    await mount(b.api, shelf);
    await click(btn("New note"));
    await type($<HTMLTextAreaElement>("textarea")!, "fits");
    await click(btn("Cancel"));
    expect($("textarea")).toBeNull();
    expect(alert()).toEqual([]);
    expect(shelf.drafts.size).toBe(SHELF_MAX);
    expect(shelf.drafts.get("")?.text).toBe("fits");
  });

  test("a draft that came off the shelf when it opened goes back to its place, though the 20 are there again", async () => {
    const b = backend();
    const shelf = newShelf();
    fill(shelf, SHELF_MAX - 1);
    shelf.drafts.set("", { id: null, rev: "", folder: "f", title: "", tags: [], text: "mine", slot: "", orig: JSON.stringify(["f", "", ""]) } as never);
    expect(shelf.drafts.size).toBe(SHELF_MAX);
    await mount(b.api, shelf);
    await click(btn("New note")); // takes its own draft off the shelf
    expect($<HTMLTextAreaElement>("textarea")!.value).toBe("mine"); // its own draft came back
    await type($<HTMLTextAreaElement>("textarea")!, "mine more");
    await click(btn("Cancel"));
    expect($("textarea")).toBeNull();
    expect(shelf.drafts.get("")?.text).toBe("mine more");
    expect(shelf.drafts.size).toBe(SHELF_MAX);
  });

  test("leaving by another way is refused the same way: another note, New note", async () => {
    const b = backend();
    const shelf = newShelf();
    fill(shelf, SHELF_MAX);
    await mount(b.api, shelf);
    await click(btn("New note"));
    await type($<HTMLTextAreaElement>("textarea")!, "stuck");
    await open("Test commands");
    expect($<HTMLTextAreaElement>("textarea")!.value).toBe("stuck");
    expect(alert()).toHaveLength(1);
    expect(b.count("note_get")).toBe(0);
    await click(btn(WORDS.back)); // the crumb's back arrow is Cancel too
    expect($("textarea")).not.toBeNull();
    expect(shelf.drafts.size).toBe(SHELF_MAX);
  });

  test("Discard changes drops only this draft and goes on to where the owner was going", async () => {
    const b = backend();
    const shelf = newShelf();
    fill(shelf, SHELF_MAX);
    const before = [...shelf.drafts.keys()];
    await mount(b.api, shelf);
    await click(btn("New note"));
    await type($<HTMLTextAreaElement>("textarea")!, "let it go");
    await open("Test commands"); // refused
    await click(btn(WORDS.discardChanges));
    await flush();
    expect(alert()).toEqual([]);
    expect($("textarea")).toBeNull();
    expect($(".nv h2")!.textContent).toBe("Test commands"); // it went on to the note it was heading for
    expect([...shelf.drafts.keys()]).toEqual(before);
    expect([...shelf.drafts.values()].some((d) => d.text === "let it go")).toBe(false);
    await click(btn("Edit")); // the notice did not stay behind
    expect($("textarea")).not.toBeNull();
    expect(alert()).toEqual([]);
  });

  test("Discard changes after a blocked Cancel puts a refusal banner away too", async () => {
    const b = backend();
    b.st.fail.set("note_create", { kind: "note_secret_detected", message: "x", why: "title" });
    const shelf = newShelf();
    fill(shelf, SHELF_MAX);
    await mount(b.api, shelf);
    await open("Test commands");
    await click(btn("Edit"));
    await type($<HTMLTextAreaElement>("textarea")!, "see [[sample-made-up-name");
    await click($$("[role=option]").find((o) => o.textContent!.startsWith("New note"))!);
    await flush();
    await click(btn("Cancel")); // no place on the shelf: the editor stays
    await click(btn(WORDS.discardChanges));
    await flush();
    expect($("textarea")).toBeNull();
    expect($(".note-banner.bad")).toBeNull();
  });

  test("a refused draft whose changes are undone leaves, and the notice does not stay for the next editor", async () => {
    const b = backend();
    const shelf = newShelf();
    fill(shelf, SHELF_MAX);
    await mount(b.api, shelf);
    await click(btn("New note"));
    await type($<HTMLTextAreaElement>("textarea")!, "typed");
    await click(btn("Cancel"));
    expect(alert()).toHaveLength(1);
    await type($<HTMLTextAreaElement>("textarea")!, ""); // back to what it was: nothing to keep
    await click(btn("Cancel"));
    expect($("textarea")).toBeNull();
    await open("Test commands");
    await click(btn("Edit"));
    expect($("textarea")).not.toBeNull();
    expect(alert()).toEqual([]);
  });

  test("Save from the full-shelf state saves the text and the notice goes", async () => {
    const b = backend();
    const shelf = newShelf();
    fill(shelf, SHELF_MAX);
    await mount(b.api, shelf);
    await click(btn("New note"));
    await field($<HTMLInputElement>(".ed-title")!, "Saved anyway");
    await type($<HTMLTextAreaElement>("textarea")!, "body");
    await click(btn("Cancel"));
    expect(alert()).toHaveLength(1);
    await click(btn("Save"));
    await flush();
    expect(b.count("note_create")).toBe(1);
    expect(alert()).toEqual([]);
    expect(shelf.drafts.size).toBe(SHELF_MAX);
    await click(btn("Edit")); // the editor of the note just saved starts clean: the notice does not wait there
    expect($("textarea")).not.toBeNull();
    expect(alert()).toEqual([]);
  });

  test("closing the page keeps the draft on the editor even when the shelf is full (the text is never dropped)", async () => {
    const b = backend();
    const shelf = newShelf();
    fill(shelf, SHELF_MAX);
    await mount(b.api, shelf);
    await click(btn("New note"));
    await type($<HTMLTextAreaElement>("textarea")!, "on screen when it closed");
    await act(async () => root.render(<div />));
    expect(shelf.drafts.get("")?.text).toBe("on screen when it closed");
    expect(shelf.open).toBe("");
    expect(shelf.drafts.size).toBe(SHELF_MAX + 1);
    await mount(b.api, shelf); // it opens again with the page, and the shelf is back to its most
    expect($<HTMLTextAreaElement>("textarea")!.value).toBe("on screen when it closed");
    expect(shelf.drafts.size).toBe(SHELF_MAX);
  });
});

describe("delete, share and who sees", () => {
  test("Delete keeps the text for Undo, which writes it back as a new note", async () => {
    const b = backend();
    await mount(b.api);
    await open("Test commands");
    await click(btn("More for this note"));
    await click(btn("Delete note"));
    await flush();
    expect(b.last("note_delete")).toEqual({ id: "d" });
    expect($(".note-gone")!.textContent).toContain("“Test commands” deleted.");
    await click(btn("Undo"));
    await flush();
    expect(b.last("note_restore")).toEqual({ id: "d" }); // the id alone: no text goes back from the screen
    expect($("h2")!.textContent).toBe("Test commands");
  });

  test("Choose who sees it shares the note, then opens its category's table; a level change is sent", async () => {
    const b = backend();
    await mount(b.api);
    await open("Test commands");
    await click(btn("Choose who sees it"));
    await flush();
    expect(b.last("note_share")).toEqual({ id: "d", shared: true });
    expect($("h2")!.textContent).toBe("Who sees demo-app");
    await click($$(".lvl button").find((x) => x.textContent === "Always")!);
    await flush();
    expect(b.last("access_set")).toEqual({ agent: "default", kind: "folder", target: "demo-app", level: "always" });
    expect($$(".lvl button").find((x) => x.getAttribute("aria-pressed") === "true")!.textContent).toBe("Always");
    expect(b.count("access_preview")).toBeGreaterThan(0);
  });

  test("the access table says what When relevant sends (title + short preview) and what a chat keeps", async () => {
    const b = backend();
    await mount(b.api);
    await open("Test commands");
    await click(btn("Choose who sees it"));
    await flush();
    const text = host.textContent ?? "";
    // The context builder (L2a) sends a title and a ~600 B excerpt of a relevant note: the words must not say "titles only"
    expect(text).toContain("each title and a short preview");
    expect(text).not.toMatch(/titles only/i);
    // Security I5: the copy in the chat's history stays after an edit or hide; deleting the chat removes it, archiving does not
    const kept = $("[data-copy-kept]")!.textContent!;
    expect(kept).toBe("Changes apply to new chats only. A note already sent to a chat stays in that chat's history on this Mac until you delete the chat (archiving keeps it).");
    expect(kept).toContain("stays in that chat's history on this Mac");
    expect(kept).toContain("until you delete the chat");
    expect(kept).toContain("archiving keeps it");
    expect(kept).not.toContain("Codex");
    expect(kept.length).toBeLessThan(200); // two lines at the page's width
    expect(text).not.toContain("Chats that already read a note keep it");
  });

  test("Stop sharing is in More, for a shared note only", async () => {
    const b = backend();
    await mount(b.api);
    await open("Reply style");
    await click(btn("More for this note"));
    await click(btn("Stop sharing with bots"));
    await flush();
    expect(b.last("note_share")).toEqual({ id: "a", shared: false });
    await click(btn("More for this note"));
    expect(btn("Stop sharing with bots")).toBeNull();
  });

  test("a failed action is said in fixed words, never the raw message", async () => {
    const b = backend();
    await mount(b.api);
    await open("Test commands");
    b.st.fail.set("note_share", { kind: "access_unsafe", message: "SECRET english" });
    await click(btn("Choose who sees it"));
    await flush();
    expect($(".notes-pane > .note-banner.bad")!.textContent).toContain("Who sees what couldn’t be saved.");
    expect(host.textContent).not.toContain("SECRET english");
  });
});

describe("keys and focus", () => {
  test("Esc closes the page (with the ring); the close button does so with the pointer's choice", async () => {
    const b = backend();
    await mount(b.api);
    await key($(".nl")!, { key: "Escape" });
    expect(closed).toEqual([true]);
    await act(async () => void $(".notes-close")!.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 })));
    expect(closed).toEqual([true, false]);
  });

  test("opening a note moves focus to its title; Back on a narrow window shows the list", async () => {
    const b = backend();
    await mount(b.api);
    await open("Test commands");
    expect(document.activeElement).toBe($("h2"));
    await click($(".crumb .back"));
    expect($(".notes-split")!.getAttribute("data-show")).toBe("list");
  });

  test("More's menu closes on Esc without closing the page", async () => {
    const b = backend();
    await mount(b.api);
    await open("Test commands");
    await click(btn("More for this note"));
    expect($(".menu")).not.toBeNull();
    await key($(".menu .mi")!, { key: "Escape" });
    expect($(".menu")).toBeNull();
    expect(closed).toEqual([]);
  });
});

describe("order of commands", () => {
  test("a list asked after a save waits for the save", async () => {
    const order: string[] = [];
    const gate = Promise.withResolvers<void>();
    const api: Api = {
      listen: async () => () => {},
      invoke: async <T,>(cmd: string) => {
        order.push(`start ${cmd}`);
        if (cmd === "note_update") await gate.promise;
        order.push(`end ${cmd}`);
        return undefined as T;
      },
    };
    const o = orderedNotesApi(api);
    const w = o.invoke("note_update", {});
    const r = o.invoke("note_list", {});
    const other = o.invoke("plugin:opener|open_url", { url: "https://example.com" });
    await other;
    expect(order).toContain("end plugin:opener|open_url"); // not held back by the save
    expect(order).not.toContain("start note_list"); // held back by it
    gate.resolve();
    await Promise.all([w, r]);
    expect(order.slice(-3)).toEqual(["end note_update", "start note_list", "end note_list"]);
  });
});

/** The page is a lazy chunk: wait until it has loaded and asked for its notes */
async function chunkLoaded(hub: { has: (cmd: string) => boolean }) {
  for (let i = 0; i < 200 && !hub.has("note_list"); i++) await act(async () => void (await new Promise((r) => setTimeout(r, 10))));
  expect(hub.has("note_list")).toBe(true);
}

describe("in the app", () => {
  test("the Notes icon opens the page, closes Memory, and Close returns focus to the icon", async () => {
    const { $, hub } = await shell();
    await click($(".notes-entry"));
    await chunkLoaded(hub);
    await hub.resolve("note_list", undefined, { notes: [], bots: [BOT], bytes: 0, limit: 1000, truncated: false, accessUnsafe: false });
    await hub.resolve("access_get", undefined, { bots: [BOT], rules: [], accessUnsafe: false });
    expect($("section.notes-pane")).not.toBeNull();
    expect($(".notes-entry")!.getAttribute("aria-current")).toBe("page");
    await click($(".memory-entry:not(.notes-entry)"));
    expect($("section.notes-pane")).toBeNull();
    expect($("section.mem")).not.toBeNull();
    await click($(".notes-entry"));
    expect($("section.mem")).toBeNull();
    await click($(".notes-close"));
    expect($("section.notes-pane")).toBeNull();
    expect(document.activeElement).toBe($(".notes-entry"));
  });
});

describe("a draft for an older version of the note (#183 I4)", () => {
  const S = WORDS.stale;
  const status = () => $$(".note-banner[role=status]").filter((e) => e.classList.contains("stale"));
  /** a real press: the pointer goes down, the focused field loses focus, then the click lands */
  async function press(el: HTMLElement | null) {
    expect(el).not.toBeNull();
    await act(async () => {
      el!.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
      (document.activeElement as HTMLElement | null)?.blur();
    });
    await click(el);
  }
  const clipboard = (writeText: (t: string) => Promise<void> | void) => {
    Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
  };
  afterEach(() => { Object.defineProperty(navigator, "clipboard", { value: undefined, configurable: true }); });

  /** "Test commands" edited and left (a draft of rev 1 on the shelf), then changed somewhere else (rev 5); Edit is the next thing pressed */
  async function scenario(shelf = newShelf()) {
    const b = backend();
    await mount(b.api, shelf);
    await open("Test commands");
    await click(btn("Edit"));
    await type($<HTMLTextAreaElement>("textarea")!, "my draft");
    await click(btn("Cancel"));
    const n = b.st.notes.find((x) => x.id === "d")!;
    Object.assign(n, { rev: 5, body: "new body" });
    await open("demo-app overview");
    await open("Test commands"); // the page reads the note again: it is rev 5 now
    return { b, shelf, n };
  }

  test("Edit keeps the old draft, shows the banner, and the editor holds the new version", async () => {
    const { shelf } = await scenario();
    await click(btn("Edit"));
    expect($<HTMLTextAreaElement>("textarea")!.value).toBe("new body");
    expect(status().map((e) => e.textContent)).toEqual([`${S.title} ${S.body}${S.copy}${S.discard}`]);
    expect(status()[0]!.nextElementSibling).toBe($(".ed-title")); // above the title
    expect(btn(S.copy)!.className).toBe("act");
    expect(btn(S.discard)!.className).toBe("act quiet");
    expect(shelf.drafts.get("d")).toBeUndefined();
    expect(shelf.drafts.get("stale:d")).toMatchObject({ title: "Test commands", text: "my draft", rev: "1" });
  });

  test("a draft for the same version is not stale: it comes back and there is no banner", async () => {
    const b = backend();
    const shelf = newShelf();
    await mount(b.api, shelf);
    await open("Test commands");
    await click(btn("Edit"));
    await type($<HTMLTextAreaElement>("textarea")!, "my draft");
    await click(btn("Cancel"));
    await click(btn("Edit"));
    expect($<HTMLTextAreaElement>("textarea")!.value).toBe("my draft");
    expect(status()).toEqual([]);
    expect([...shelf.drafts.keys()]).toEqual([]);
  });

  test("Copy draft puts the title, a blank line and the text on the clipboard; the line says so and Copy goes, Discard stays", async () => {
    const { shelf } = await scenario();
    const writeText = vi.fn(async () => {});
    clipboard(writeText);
    await click(btn("Edit"));
    await press(btn(S.copy));
    expect(writeText).toHaveBeenCalledWith("Test commands\n\nmy draft");
    expect(status().map((e) => e.textContent)).toEqual([`${S.copied}${S.discard}`]);
    expect(btn(S.copy)).toBeNull();
    expect(shelf.drafts.has("stale:d")).toBe(true); // copying is not discarding
    expect($<HTMLTextAreaElement>("textarea")!.value).toBe("new body");
  });

  test("a copy that fails says so and keeps both buttons, and the draft", async () => {
    for (const writeText of [vi.fn(async () => { throw new Error("no"); }), undefined]) {
      const { shelf } = await scenario();
      if (writeText) clipboard(writeText); // the other round: no clipboard at all
      await click(btn("Edit"));
      await press(btn(S.copy));
      expect(status().map((e) => e.textContent)).toEqual([`${S.copyFailed}${S.copy}${S.discard}`]);
      expect(shelf.drafts.get("stale:d")?.text).toBe("my draft");
      await act(async () => root.render(<div />));
    }
  });

  test("Discard draft removes it from the shelf and the banner goes; the editor keeps the new version", async () => {
    const { shelf } = await scenario();
    await click(btn("Edit"));
    await press(btn(S.discard));
    expect(status()).toEqual([]);
    expect(shelf.drafts.has("stale:d")).toBe(false);
    expect($<HTMLTextAreaElement>("textarea")!.value).toBe("new body");
    await click(btn("Cancel"));
    await click(btn("Edit"));
    expect(status()).toEqual([]); // nothing left to show
  });

  test("Discard after a copy removes the draft too", async () => {
    const { shelf } = await scenario();
    clipboard(async () => {});
    await click(btn("Edit"));
    await press(btn(S.copy));
    await press(btn(S.discard));
    expect(status()).toEqual([]);
    expect(shelf.drafts.has("stale:d")).toBe(false);
  });

  test("Delete note removes its older-version draft too: no stale:<id> key is left on the shelf (#209)", async () => {
    const { b, shelf } = await scenario();
    await click(btn("Edit"));
    await click(btn("Cancel")); // the banner goes, the old draft stays on the shelf
    expect(shelf.drafts.has("stale:d")).toBe(true);
    await click(btn("More for this note"));
    await click(btn("Delete note"));
    await flush();
    expect(b.last("note_delete")).toEqual({ id: "d" });
    expect([...shelf.drafts.keys()]).toEqual([]); // no orphan, and the draft of another note is not touched (below)
  });

  test("Delete note leaves other notes' drafts, old or not, alone (#209)", async () => {
    const { shelf } = await scenario();
    const other = { id: "x", slot: "x", rev: "1", folder: "demo-app", title: "Other", tags: [], text: "mine", orig: "" } as never;
    shelf.drafts.set("x", other);
    shelf.drafts.set("stale:x", { ...(other as object), slot: "stale:x" } as never);
    await click(btn("Edit"));
    await click(btn("Cancel"));
    await click(btn("More for this note"));
    await click(btn("Delete note"));
    await flush();
    expect([...shelf.drafts.keys()].sort()).toEqual(["stale:x", "x"]);
  });

  test("the banner is back when the page opens again with the note's editor (shelf.open), and Discard still removes the draft (#209)", async () => {
    const { shelf } = await scenario();
    await click(btn("Edit"));
    await type($<HTMLTextAreaElement>("textarea")!, "new body plus more"); // an unsaved change in the editor
    await act(async () => root.render(<div />)); // the page closes: the editor's draft is put away as the open one
    expect(shelf.open).toBe("d");
    expect(shelf.drafts.has("stale:d")).toBe(true);
    await mount(backend().api, shelf);
    expect($<HTMLTextAreaElement>("textarea")!.value).toBe("new body plus more");
    expect(status().map((e) => e.textContent)).toEqual([`${S.title} ${S.body}${S.copy}${S.discard}`]);
    await press(btn(S.discard));
    expect(status()).toEqual([]);
    expect(shelf.drafts.has("stale:d")).toBe(false);
  });

  test("opening again with an editor that has no older draft shows no banner (#209)", async () => {
    const b = backend();
    const shelf = newShelf();
    await mount(b.api, shelf);
    await open("Test commands");
    await click(btn("Edit"));
    await type($<HTMLTextAreaElement>("textarea")!, "my draft");
    await act(async () => root.render(<div />));
    await mount(b.api, shelf);
    expect($<HTMLTextAreaElement>("textarea")!.value).toBe("my draft");
    expect(status()).toEqual([]);
  });

  test("Cancel hides the banner; the draft stays and the banner is back on the next Edit", async () => {
    const { shelf } = await scenario();
    await click(btn("Edit"));
    await click(btn("Cancel"));
    expect(status()).toEqual([]);
    expect(shelf.drafts.get("stale:d")?.text).toBe("my draft");
    await click(btn("Edit"));
    expect(status()).toHaveLength(1);
    expect($<HTMLTextAreaElement>("textarea")!.value).toBe("new body");
  });

  test("Save of the new version hides the banner and saves what the editor held; the draft stays", async () => {
    const { b, shelf } = await scenario();
    await click(btn("Edit"));
    await type($<HTMLTextAreaElement>("textarea")!, "new body, edited");
    await click(btn("Save"));
    await flush();
    expect(b.last("note_update")).toMatchObject({ id: "d", baseRev: "5", body: "new body, edited" });
    expect(status()).toEqual([]);
    expect(shelf.drafts.get("stale:d")?.text).toBe("my draft");
    await click(btn("Edit"));
    expect(status()).toHaveLength(1);
  });

  test("changes to the new version, put away on Cancel, never overwrite the old draft", async () => {
    const { shelf } = await scenario();
    await click(btn("Edit"));
    await type($<HTMLTextAreaElement>("textarea")!, "new body, edited");
    await click(btn("Cancel"));
    expect(shelf.drafts.get("d")?.text).toBe("new body, edited");
    expect(shelf.drafts.get("stale:d")?.text).toBe("my draft");
    await click(btn("Edit")); // the new version's draft has the note's rev: it comes back, the old one still waits
    expect($<HTMLTextAreaElement>("textarea")!.value).toBe("new body, edited");
    expect(status()).toHaveLength(1);
    expect(shelf.drafts.get("stale:d")?.text).toBe("my draft");
  });

  test("a second older draft of the same note joins the first one's text: neither is lost", async () => {
    const { b, shelf, n } = await scenario();
    await click(btn("Edit"));
    await type($<HTMLTextAreaElement>("textarea")!, "second draft");
    await click(btn("Cancel")); // slot d: rev 5
    Object.assign(n, { rev: 9, body: "newest body" });
    await open("demo-app overview");
    await open("Test commands");
    await click(btn("Edit"));
    expect($<HTMLTextAreaElement>("textarea")!.value).toBe("newest body");
    const kept = shelf.drafts.get("stale:d")!;
    expect(kept.text).toContain("second draft");
    expect(kept.text).toContain("my draft");
    expect(shelf.drafts.get("d")).toBeUndefined();
    expect(b.count("note_update")).toBe(0);
  });

  test("the banner shows only in that note's editor", async () => {
    const { shelf } = await scenario();
    await click(btn("Edit"));
    expect(status()).toHaveLength(1);
    await click(btn("Cancel"));
    await open("demo-app overview");
    await click(btn("Edit"));
    expect(status()).toEqual([]);
    await click(btn("Cancel"));
    await click(btn("New note"));
    expect(status()).toEqual([]);
    expect(shelf.drafts.has("stale:d")).toBe(true);
  });

  test("old drafts do not count against the shelf's most, and a full shelf never drops them", async () => {
    const { shelf } = await scenario();
    for (let i = 0; i < SHELF_MAX - 1; i++) {
      const slot = `other-${i}`;
      shelf.drafts.set(slot, { id: slot, rev: "1", folder: "f", title: `T${i}`, tags: [], text: `text ${i}`, slot, orig: "[]" } as never);
    }
    await click(btn("Edit")); // finds the old draft: it moves to stale:d, 19 drafts wait
    await type($<HTMLTextAreaElement>("textarea")!, "one more");
    await click(btn("Cancel")); // the 20th: there is room
    expect($$(".note-banner.bad[role=alert]")).toEqual([]);
    expect(shelf.drafts.has("d")).toBe(true);
    await click(btn("New note"));
    await type($<HTMLTextAreaElement>("textarea")!, "no room");
    await click(btn("Cancel")); // the 21st: refused, nothing dropped
    expect($$(".note-banner.bad[role=alert]").map((e) => e.textContent)).toEqual([`${WORDS.shelfFull(SHELF_MAX)}${WORDS.discardChanges}`]);
    expect(shelf.drafts.get("stale:d")?.text).toBe("my draft");
    expect(shelf.drafts.size).toBe(SHELF_MAX + 1);
  });
});

describe("levels, an unread folder, and the way back", () => {
  test("a subcategory shows the level its category really gives, and nothing lower can be chosen", async () => {
    const b = backend(seed().map((n) => (n.id === "d" ? { ...n, folder: "demo-app/deep", shared: true } : n)));
    b.st.rules = [{ agent: "default", kind: "folder", target: "demo-app", level: "relevant" }];
    await mount(b.api);
    await click(btn(WORDS.whoSees("demo-app/deep")));
    await flush();
    const level = (word: string) => $$(".lvl button").find((x) => x.textContent === word) as HTMLButtonElement;
    expect(level("When relevant").getAttribute("aria-pressed")).toBe("true");
    expect(level("Never").getAttribute("aria-pressed")).toBe("false");
    expect(level("Never").disabled).toBe(true);
    expect(level("Always").disabled).toBe(false);
    expect($(".tbl small")!.textContent).toBe("When relevant, from demo-app. To lower it, change demo-app.");
  });

  test("no rows because a folder can't be seen: it says so instead of looking like no notes, and Try again reads again", async () => {
    const b = backend([]);
    b.st.unread = true;
    await mount(b.api);
    expect($(".notes-empty")).toBeNull();
    expect($(".nl [role=alert]")!.textContent).toContain("The Notes folder can’t be read right now.");
    expect($(".nl")!.textContent).not.toContain(WORDS.count(0));
    b.st.unread = false;
    b.st.notes = seed();
    await click(btn("Try again"));
    await flush();
    expect(b.last("note_list")).toEqual({ refresh: true });
    expect($$(".nrow")).toHaveLength(3);
    expect($(".nl [role=alert]")).toBeNull();
  });

  test("Back from a note puts the focus on its row", async () => {
    const b = backend();
    await mount(b.api);
    await open("Test commands");
    await click(btn("All notes"));
    await flush();
    expect(document.activeElement?.textContent).toContain("Test commands");
    expect(document.activeElement?.classList.contains("nrow")).toBe(true);
  });

  test("a note that can't be opened says read, not written; Try again opens it and brings the missing rows back", async () => {
    const b = backend();
    await mount(b.api);
    b.st.unread = true;
    const all = b.st.notes;
    b.st.notes = all.slice(0, 2); // one row went: its folder can't be seen
    b.st.fail.set("note_get", { kind: "note_unsafe", message: "x" });
    await open("Reply style");
    const banner = () => $(".notes-pane > .note-banner.bad");
    expect(banner()!.querySelector("p")!.textContent).toBe("This note can’t be read right now.");
    b.st.fail.delete("note_get");
    b.st.unread = false;
    b.st.notes = all;
    await click(btn("Try again"));
    await flush();
    expect(banner()).toBeNull();
    expect($("h2")!.textContent).toBe("Reply style");
    expect($$(".nrow")).toHaveLength(3);
  });

  test("a damaged note file offers Try again; once repaired the note opens and the list is read again", async () => {
    const b = backend();
    await mount(b.api);
    b.st.fail.set("note_get", { kind: "note_unreadable", message: "x" });
    await open("Reply style");
    const banner = () => $(".notes-pane > .note-banner.bad");
    expect(banner()!.querySelector("p")!.textContent).toContain("Thoth can’t use this note’s file.");
    expect(document.activeElement?.textContent).toBe("Try again");
    b.st.fail.delete("note_get");
    b.st.notes = b.st.notes.map((n) => (n.title === "Test commands" ? { ...n, title: "Test runs" } : n));
    await click(btn("Try again"));
    await flush();
    expect(banner()).toBeNull();
    expect($("h2")!.textContent).toBe("Reply style");
    expect($$(".nrow .t").map((t) => t.textContent)).toContain("Test runs");
  });

  test("with rows missing, the next note that opens reads the list again", async () => {
    const b = backend();
    const all = b.st.notes;
    b.st.unread = true;
    b.st.notes = all.slice(0, 2);
    await mount(b.api);
    expect($$(".nrow")).toHaveLength(2);
    b.st.unread = false;
    b.st.notes = all;
    await open("Reply style");
    await flush();
    expect($$(".nrow")).toHaveLength(3);
  });

  test("Delete and Save that are refused still say the folder can't be written", async () => {
    const b = backend();
    await mount(b.api);
    await open("Test commands");
    b.st.fail.set("note_delete", { kind: "note_unsafe", message: "x" });
    await click(btn("More for this note"));
    await click(btn("Delete note"));
    await flush();
    expect($(".notes-pane > .note-banner.bad p")!.textContent).toBe("The Notes folder can’t be written right now.");
    expect(btn("Try again")).toBeNull();
  });

  test("a delete that failed and then worked leaves no old error beside Undo", async () => {
    const b = backend();
    await mount(b.api);
    await open("Test commands");
    b.st.fail.set("note_delete", { kind: "note_io", message: "x" });
    await click(btn("More for this note"));
    await click(btn("Delete note"));
    await flush();
    expect($(".note-banner.bad")).not.toBeNull();
    b.st.fail.delete("note_delete");
    await click(btn("More for this note"));
    await click(btn("Delete note"));
    await flush();
    expect($(".note-gone")).not.toBeNull();
    expect($(".note-banner.bad")).toBeNull();
  });

  test("with only some rows missing a quiet line says so, and it goes when all are back", async () => {
    const b = backend();
    await mount(b.api);
    const line = () => $(".nl")!.textContent!.includes("Some notes can’t be read right now.");
    expect(line()).toBe(false);
    b.st.unread = true;
    await open("Reply style");
    await click(btn("All notes"));
    await open("Test commands"); // the open before it did not read the list again: it was whole then
    b.st.fail.set("note_get", { kind: "note_unsafe", message: "x" });
    await open("Reply style");
    expect(line()).toBe(true);
    expect($(".nl [role=alert]")).toBeNull();
    b.st.fail.delete("note_get");
    b.st.unread = false;
    await click(btn("Try again"));
    await flush();
    expect(line()).toBe(false);
  });

  test("an open that fails puts the focus on Try again, also the second time, and Dismiss goes back to the row", async () => {
    const b = backend();
    await mount(b.api);
    b.st.fail.set("note_get", { kind: "note_unsafe", message: "x" });
    await open("Reply style");
    expect(document.activeElement?.textContent).toBe("Try again");
    await click(btn("Try again"));
    await flush();
    expect(document.activeElement?.textContent).toBe("Try again");
    await click(btn("Dismiss"));
    await flush();
    expect(document.activeElement?.classList.contains("nrow")).toBe(true);
    expect(document.activeElement?.textContent).toContain("Reply style");
  });

  test("when Try again brings the list back the focus goes to the search box; while it can't, it stays", async () => {
    const b = backend([]);
    b.st.unread = true;
    await mount(b.api);
    const again = btn("Try again")!;
    again.focus();
    await click(again);
    await flush();
    expect(document.activeElement).toBe(btn("Try again"));
    b.st.unread = false;
    b.st.notes = seed();
    await click(btn("Try again"));
    await flush();
    expect(document.activeElement).toBe($(".nl input"));
  });
});

describe("an open or a list that comes late, and links", () => {
  /** `cmd` answers only once the gate is opened */
  const slow = (b: ReturnType<typeof backend>, cmd: string) => {
    const gate = Promise.withResolvers<void>();
    const orig = b.api.invoke;
    b.api.invoke = async <T,>(c: string, a?: Record<string, unknown>) => { if (c === cmd) await gate.promise; return orig<T>(c, a); };
    return gate;
  };
  const row = (title: string) => $$(".nrow").find((b) => b.querySelector(".t")?.textContent === title)!;

  test("a failed open shows the focus ring when the row was pressed by keyboard, not by mouse", async () => {
    const b = backend();
    await mount(b.api);
    b.st.fail.set("note_get", { kind: "note_unsafe", message: "x" });
    await act(async () => { row("Reply style").dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 })); });
    await flush();
    expect((document.activeElement as HTMLElement).dataset.ring).toBe("off");
    await act(async () => { row("Test commands").click(); }); // detail 0: Enter or Space
    await flush();
    expect(document.activeElement?.textContent).toBe("Try again");
    expect((document.activeElement as HTMLElement).dataset.ring).toBe("on");
  });

  test("a slow open that fails leaves the focus in the search box being typed in", async () => {
    const b = backend();
    await mount(b.api);
    const gate = slow(b, "note_get");
    b.st.fail.set("note_get", { kind: "note_unsafe", message: "x" });
    await open("Reply style");
    $<HTMLInputElement>(".nl input")!.focus();
    await act(async () => gate.resolve());
    await flush();
    expect($(".notes-pane > .note-banner.bad")).not.toBeNull();
    expect(document.activeElement).toBe($(".nl input"));
  });

  test("a list that comes back late leaves the focus in the box being typed in", async () => {
    const b = backend();
    const all = b.st.notes;
    b.st.unread = true;
    b.st.notes = [];
    await mount(b.api);
    const gate = slow(b, "note_list");
    await click(btn("Try again"));
    await click(btn("New note"));
    expect(document.activeElement).toBe($(".ed-title"));
    b.st.unread = false;
    b.st.notes = all;
    await act(async () => gate.resolve());
    await flush();
    expect(document.activeElement).toBe($(".ed-title"));
  });

  test("notes that are links are said in a quiet line, with notes listed and with none", async () => {
    const words = "Some notes aren’t shown. Their files are links to other files, and Thoth doesn’t open those.";
    const b = backend();
    b.st.linked = true;
    await mount(b.api);
    expect($(".nl [role=status]")!.textContent).toBe(words);
    expect(btn("Try again")).toBeNull();
    await act(async () => root.unmount());
    root = createRoot(host);
    b.st.notes = [];
    await mount(b.api);
    expect($(".notes-empty [role=status]")!.textContent).toBe(words);
    expect($("[role=alert]")).toBeNull();
    expect(btn("Try again")).toBeNull();
  });
});
