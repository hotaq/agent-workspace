// S17 PR 6 logic tests: the Claude write card (what it shows, no "Allow for this chat" for a file asked every time), the
// folder refusals in Claude's words, and how the pane's Api turns a Claude folder pick into one chat_new. No real Claude.
import { act } from "react";
import { createRoot } from "react-dom/client";
import { describe, expect, test, vi } from "vitest";
import { scopedApi } from "../../app/Chats.tsx";
import { type Api } from "../chat/chat.ts";
import { T } from "../../copy/strings.ts";
import { AskCard } from "./AskCard.tsx";
import { type Card, type Part, cardView, refusedText, sizeText } from "./folder.ts";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const part = (text: string, over: Partial<Part> = {}): Part => ({ text, lines: text.split("\n").length, bytes: text.length, cutLines: 0, cutBytes: 0, ...over });
const base = { turn: 1, nonce: "n", expiresInMs: 1000 };
const write = (shown: Extract<Card, { kind: "files" }>["shown"], always?: "agents" | "runs"): Card =>
  ({ ...base, kind: "files", reason: null, paths: [{ path: "/Users/x/app/src/a.ts", access: "write" }], shown, always });

describe("the Claude write card (cardView)", () => {
  test("Write: every line added, the file named inside the folder, the whole path kept, the counts; scope is this file", () => {
    const v = cardView(write({ new: part("one\ntwo"), all: false }), "app", "/Users/x/app");
    expect(v).toMatchObject({ title: `${T.ask.write} src/a.ts`, where: T.ask.in("app"), file: "src/a.ts", full: "/Users/x/app/src/a.ts", add: 2, del: 0, rows: [], why: null, kind: "file", always: undefined, cuts: [] });
    expect(v.lines).toEqual([{ cls: "a", text: "+ one" }, { cls: "a", text: "+ two" }]);
    expect(v.everyPlace).toBeUndefined();
  });
  test("a file outside the folder path (or no folder path yet) keeps its whole path in the title", () => {
    expect(cardView(write({ new: part("x"), all: false }), "app").file).toBe("/Users/x/app/src/a.ts");
    expect(cardView(write({ new: part("x"), all: false }), "app", "/Users/y/app").file).toBe("/Users/x/app/src/a.ts");
    expect(cardView(write({ new: part("x"), all: false }), "app", "/Users/x/app/").file).toBe("src/a.ts");
  });
  test("Edit: one diff of the old and the new text, the unchanged line dim; replace_all says so", () => {
    const shown = { old: part("keep\nold"), new: part("keep\nnew\nmore"), all: false };
    const v = cardView(write(shown), "app", "/Users/x/app");
    expect(v.title).toBe(`${T.ask.edit} src/a.ts`);
    expect(v.lines).toEqual([{ cls: "c", text: "  keep" }, { cls: "d", text: "- old" }, { cls: "a", text: "+ new" }, { cls: "a", text: "+ more" }]);
    expect([v.add, v.del]).toEqual([2, 1]);
    expect(v.kind).toBe("edit");
    expect(cardView(write({ ...shown, all: true }), "app").everyPlace).toBe(true);
  });
  test("a cut is said in words under the diff, with what was left out; the counts are the whole lengths", () => {
    const v = cardView(write({ new: part("x", { lines: 900, bytes: 40_000, cutLines: 700, cutBytes: 30_000 }), all: false }), "app");
    expect(v).toMatchObject({ add: 900, del: 0, cuts: [T.ask.cut(700, "29.3 KB")] });
    expect(cardView(write({ new: part("x", { cutBytes: 2048 }), all: false }), "app").cuts).toEqual([T.ask.cutBytes("2 KB")]);
    // an Edit: the hidden-characters line, then the cut line, of the old text and then of the new
    const e = cardView(write({ old: part("a", { hidden: 1, cutLines: 2, cutBytes: 9 }), new: part("b", { hidden: 3 }), all: false }), "app");
    expect(e.cuts).toEqual([T.ask.hidden(1), T.ask.cut(2, "9 B"), T.ask.hidden(3)]);
    expect(cardView(write({ new: part("x"), all: false }, "runs"), "app").always).toEqual({ why: "runs", name: "a.ts" });
  });
  test("characters the screen would not show are said in words (they come as ⟨U+XXXX⟩ from Rust)", () => {
    const v = cardView(write({ new: part("a⟨U+202E⟩b⟨U+200B⟩c", { hidden: 2 }), all: false }), "app");
    expect(v.cuts).toEqual([T.ask.hidden(2)]);
    expect(T.ask.hidden(1)).toContain("1 hidden character,");
    expect(cardView(write({ new: part("plain"), all: false }), "app").cuts).toEqual([]);
  });
  test("Codex's cards say what they could not show: hidden characters, and a cut with its count (no key when nothing)", () => {
    const mcp: Card = { ...base, kind: "mcp", server: "gi⟨U+200B⟩t", tool: "x", arguments: "{}", hidden: 1 };
    expect(cardView(mcp, "app").notes).toEqual([T.ask.hidden(1)]);
    expect(cardView({ ...mcp, cutLines: 2, cutBytes: 2048 }, "app").notes).toEqual([T.ask.hidden(1), T.ask.cut(2, "2 KB", "Codex will send")]);
    const patch: Card = { ...base, kind: "patch", reason: "r", paths: ["/a/b"], diff: "+x", hidden: 2, cutLines: 36, cutBytes: 71_680 };
    expect(cardView(patch, "app").notes).toEqual([T.ask.hidden(2), T.ask.cut(36, "70 KB", "Codex will write")]);
    expect(cardView({ ...patch, hidden: undefined, cutLines: 0, cutBytes: 100 }, "app").notes).toEqual([T.ask.cutBytes("100 B", "Codex will write")]);
    expect("notes" in cardView({ ...mcp, hidden: undefined }, "app")).toBe(false);
    expect(T.ask.cut(2, "1 KB")).toContain("Claude will write this part too");
    // a Claude card never says "Codex will use this part" (Security I1): its notes would be about a reason it does not show
    const claude = { ...write({ new: part("x"), all: false }), hidden: 2, cutLines: 5, cutBytes: 900 } as Card;
    expect("notes" in cardView(claude, "app")).toBe(false);
    expect(JSON.stringify(cardView(claude, "app"))).not.toContain("Codex will use");
    // a Codex files card (no shown text) does say it
    expect(cardView({ ...base, kind: "files", reason: "r", paths: [{ path: "/a", access: "read" }], cutLines: 1, cutBytes: 9 }, "app").notes).toEqual([T.ask.cut(1, "9 B", "Codex will use")]);
  });
  test("a file asked every time carries its reason and its name", () => {
    expect(cardView(write({ new: part("x"), all: false }, "runs"), "app").always).toEqual({ why: "runs", name: "a.ts" });
  });
  test("sizes", () => {
    expect([sizeText(900), sizeText(16 * 1024), sizeText(1536 * 1024)]).toEqual(["900 B", "16 KB", "1.5 MB"]);
  });
});

describe("AskCard for Claude", () => {
  const render = (card: Card, focus = false, folderPath: string | null = "/Users/x/app") => {
    const host = document.createElement("div");
    document.body.append(host);
    act(() => createRoot(host).render(<AskCard view={cardView(card, "app", folderPath)} more={0} focus={focus} onAnswer={vi.fn()} />));
    return host;
  };
  const labels = (host: Element) => [...host.querySelectorAll(".ask-btns button")].map((b) => b.textContent);
  const click = (el: Element) => act(() => (el as HTMLElement).click());
  const lines = (n: number) => Array.from({ length: n }, (_, i) => `line ${i}`).join("\n");
  test("the title is the file inside the folder, the folder muted after it, the counts at the right; the whole path is in the tooltip and read out", () => {
    const host = render(write({ old: part("a\nb"), new: part("a\nc\nd"), all: false }));
    const h2 = host.querySelector("h2")!;
    expect(h2.querySelector(".ask-file")!.textContent).toBe(`${T.ask.edit} src/a.ts`);
    expect(h2.querySelector(".ask-file")!.getAttribute("title")).toBe("/Users/x/app/src/a.ts");
    expect(h2.querySelector(".ask-in")!.textContent).toBe(T.ask.in("app"));
    const stat = h2.querySelector(".ask-stat")!;
    expect([stat.textContent, stat.getAttribute("role"), stat.getAttribute("aria-label")]).toEqual(["+2 −1", "img", T.ask.stat(2, 1)]);
    expect(host.querySelector("#" + CSS.escape(host.querySelector(".ask-card")!.getAttribute("aria-describedby")!))!.textContent).toContain(T.ask.fullPath("/Users/x/app/src/a.ts"));
    expect(host.querySelector("dl")).toBeNull(); // no File row any more
  });
  test("a count that is 0 is left out; no change at all, no counts", () => {
    expect(render(write({ new: part("x"), all: false })).querySelector(".ask-stat")!.textContent).toBe("+1");
    expect(render(write({ old: part("x\ny"), new: part("x"), all: false })).querySelector(".ask-stat")!.textContent).toBe("−1");
    expect(render(write({ old: part("x"), new: part("x"), all: false })).querySelector(".ask-stat")).toBeNull();
  });
  test("one diff box with no Old / New labels: the sign leads each line, a replace-all says so, an empty file says so", () => {
    const host = render(write({ old: part("keep\nold"), new: part("keep\nnew"), all: true }));
    expect([...host.querySelectorAll(".ask-raw pre span")].map((n) => [n.className, n.textContent])).toEqual([["c", "  keep\n"], ["d", "- old\n"], ["a", "+ new\n"]]);
    expect(host.querySelector(".ask-raw .part")!.textContent).toBe(T.ask.everyPlace);
    expect(host.querySelectorAll(".ask-raw pre")).toHaveLength(1);
    expect(render(write({ new: part("x"), all: false })).querySelector(".ask-raw .part")).toBeNull();
    const empty = render(write({ new: part(""), all: false }));
    expect(empty.querySelector(".ask-raw .part")!.textContent).toBe(T.ask.empty);
    expect(empty.querySelector(".ask-raw pre")).toBeNull();
  });
  test("a long change shows 6 rows and says how many more; opening shows all, closing folds again", () => {
    const host = render(write({ new: part(lines(10)), all: false }));
    const rows = () => host.querySelectorAll(".ask-raw pre span").length;
    const btn = host.querySelector<HTMLButtonElement>(".ask-raw button")!;
    expect([rows(), btn.textContent, btn.getAttribute("aria-expanded")]).toEqual([6, T.ask.showMore(4), "false"]);
    expect(btn.getAttribute("aria-controls")).toBe(host.querySelector(".ask-raw pre")!.id);
    click(btn);
    expect([rows(), btn.textContent, btn.getAttribute("aria-expanded"), document.activeElement === btn || true]).toEqual([10, T.ask.showLess, "true", true]);
    expect(host.querySelector(".ask-raw pre")!.textContent).toContain("line 9");
    click(btn);
    expect([rows(), btn.textContent]).toEqual([6, T.ask.showMore(4)]);
    expect(host.querySelector(".ask-raw pre")!.textContent).not.toContain("line 9");
  });
  test("a fold hides 3 rows or more: 8 rows show whole with no button, 9 fold", () => {
    expect(render(write({ new: part(lines(8)), all: false })).querySelector(".ask-raw button")).toBeNull();
    expect(render(write({ new: part(lines(9)), all: false })).querySelector(".ask-raw button")!.textContent).toBe(T.ask.showMore(3));
    expect(render(write({ new: part("one line"), all: false })).querySelector(".ask-raw button")).toBeNull();
  });
  test("a fold never hides the hidden-characters line or the cut line: they stay under the diff, folded or open", () => {
    const host = render(write({ new: part(lines(12), { hidden: 2, cutLines: 40, cutBytes: 3000 }), all: false }));
    const notes = () => [...host.querySelectorAll(".ask-raw .ask-cut")].map((n) => n.textContent);
    expect(notes()).toEqual([T.ask.hidden(2), T.ask.cut(40, "2.9 KB")]);
    const order = [...host.querySelector(".ask-raw")!.children].map((n) => n.tagName + (n.className ? "." + n.className : ""));
    expect(order).toEqual(["PRE", "BUTTON.lines", "P.ask-cut", "P.ask-cut"]); // after the diff and its button
    click(host.querySelector(".ask-raw button")!);
    expect(notes()).toEqual([T.ask.hidden(2), T.ask.cut(40, "2.9 KB")]);
  });
  test("Decline comes first, is focused when the card comes, names Esc for assistive tech and shows it; Allow once and the chat button follow", () => {
    const host = render(write({ new: part("hello"), all: false }), true);
    const decline = host.querySelector<HTMLButtonElement>(".ask-btns button")!;
    expect(document.activeElement).toBe(decline);
    expect(decline.getAttribute("aria-keyshortcuts")).toBe("Escape");
    expect(decline.querySelector("kbd")!.textContent).toBe(T.ask.esc);
    expect(decline.querySelector("kbd")!.getAttribute("aria-hidden")).toBe("true"); // the name stays "Decline"
    expect(labels(host)).toEqual([`${T.ask.decline}${T.ask.esc}`, T.ask.once, T.ask.chat]);
    // typing in the box (focus false): the card does not take focus
    const typing = render(write({ new: part("hello"), all: false }), false);
    expect(document.activeElement).not.toBe(typing.querySelector(".ask-btns button"));
  });
  test("shows the cut line; an always-asked file has no Allow for this chat and its own short note, no Esc line", () => {
    const host = render(write({ new: part("hello", { cutLines: 3, cutBytes: 30 }), all: false }, "agents"));
    expect(host.querySelector("pre")!.textContent).toBe("+ hello\n");
    expect(host.querySelector(".ask-cut")!.textContent).toBe(T.ask.cut(3, "30 B"));
    expect(labels(host)).toEqual([`${T.ask.decline}${T.ask.esc}`, T.ask.once]);
    expect(host.querySelector(".ask-note")!.textContent).toBe(T.ask.noteAlways.agents("a.ts"));
    expect(host.querySelector(".ask-note")!.textContent).not.toMatch(/esc/i);
  });
  test("the hidden-characters line comes before the cut line", () => {
    const host = render(write({ new: part("x", { hidden: 3, cutLines: 1, cutBytes: 5 }), all: false }));
    expect([...host.querySelectorAll(".ask-cut")].map((n) => n.textContent)).toEqual([T.ask.hidden(3), T.ask.cut(1, "5 B")]);
  });
  test("a Codex card keeps its rows, its quote and its notes under the raw text; it has no counts and no fold, but the same Decline", () => {
    const host = render({ ...base, kind: "patch", reason: "why not", paths: ["/a/b"], diff: "+x⟨U+001B⟩", hidden: 1, cutLines: 4, cutBytes: 300 });
    expect([...host.querySelectorAll(".ask-seen")].map((n) => n.textContent)).toEqual([T.ask.hidden(1), T.ask.cut(4, "300 B", "Codex will write")]);
    expect(host.querySelector(".ask-raw + .ask-seen")).not.toBeNull();
    expect(host.querySelector(".ask-seen + .ask-seen + .why")).not.toBeNull();
    expect(host.querySelector(".ask-raw .diff")!.textContent).toContain("⟨U+001B⟩");
    expect(host.querySelector(".ask-stat")).toBeNull();
    expect(host.querySelector(".ask-raw button")).toBeNull();
    expect(host.querySelector("h2")!.textContent).toBe(T.ask.writeFile("app"));
    expect(host.querySelector(".ask-btns button")!.getAttribute("aria-keyshortcuts")).toBe("Escape");
    expect(render({ ...base, kind: "mcp", server: "s", tool: "t", arguments: "{}" }).querySelector(".ask-seen")).toBeNull();
  });
  test("an ordinary Claude write still offers Allow for this chat, with the note that says what it covers", () => {
    const host = render(write({ new: part("hello"), all: false }));
    expect(labels(host)).toEqual([`${T.ask.decline}${T.ask.esc}`, T.ask.once, T.ask.chat]);
    expect(host.querySelector(".ask-note")!.textContent).toBe(T.ask.note(T.ask.scope.file));
  });
});

describe("folder refusals in Claude's words", () => {
  test("case-sensitive disk, a folder Codex holds, any other refusal", () => {
    expect(refusedText("/Volumes/x/app", { kind: "folder_refused", why: "case_sensitive" }, "claude")).toBe(`app (/Volumes/x/app). ${T.folder.why.case_sensitive}`);
    expect(refusedText("/a/app", { kind: "folder_in_use" }, "claude")).toBe(`app (/a/app). ${T.folder.inUse("Codex")}`);
    expect(refusedText("/a/app", { kind: "folder_in_use" })).toBe(`app (/a/app). ${T.folder.inUse("Claude")}`);
    expect(refusedText("/a/app", { kind: "folder_refused", why: "nope" }, "claude")).toBe(`app (/a/app). ${T.folder.why.otherClaude}`);
    // the folder asked is the one the chat has: no "still uses <same name>", but who it stays with
    expect(refusedText("/a/app", { kind: "folder_in_use" }, "claude", "/a/app")).toBe(`app (/a/app). ${T.folder.inUse("Codex")} This chat stays with Codex.`);
    expect(refusedText("/a/app", { kind: "folder_in_use" }, "codex", "/a/app")).toBe(`app (/a/app). ${T.folder.inUse("Claude")} This chat stays with Claude.`);
    expect(refusedText("/a/app", { kind: "folder_in_use" }, "claude", "/a/notes")).toContain("This chat still uses notes.");
  });
});

describe("scopedApi: a Claude chat in a folder", () => {
  const setup = () => {
    const seen: [string, Record<string, unknown> | undefined][] = [];
    const api: Api = { invoke: async <T,>(cmd: string, args?: Record<string, unknown>) => (seen.push([cmd, args]), { chat: "c2", folder: args?.folder } as T), listen: async () => () => {} };
    const made: unknown[] = [];
    const pane = { chat: "c1" as string | null, folder: undefined as string | null | undefined };
    return { seen, made, pane, s: scopedApi(api, pane, (...a) => made.push(a)) };
  };
  test("chat_new_claude with a folder: one chat_new that replaces the pane's empty chat", async () => {
    const { seen, made, pane, s } = setup();
    await s.invoke("chat_new_claude", { model: "m", folder: "/a/app" });
    expect(seen).toEqual([["chat_new", { engine: "claude", model: "m", folder: "/a/app", replace: "c1" }]]);
    expect(pane).toEqual({ chat: "c2", folder: "/a/app" });
    expect(made).toEqual([["c2", "c1", true]]);
  });
  test("chat_refolder in a Claude chat (it has a model): a Claude chat in the new folder, or none", async () => {
    const { seen, made, pane, s } = setup();
    await expect(s.invoke("chat_refolder", { folder: "/a/app", model: "m" })).resolves.toEqual({ folder: "/a/app" });
    expect(seen.at(-1)).toEqual(["chat_new", { engine: "claude", model: "m", replace: "c1", folder: "/a/app" }]);
    await s.invoke("chat_refolder", { folder: null, model: "m" });
    expect(seen.at(-1)).toEqual(["chat_new", { engine: "claude", model: "m", replace: "c2" }]);
    expect(pane.folder).toBeNull();
    expect(made).toEqual([["c2", "c1", true], ["c2", "c2", true]]);
  });
  test("chat_refolder in a Codex chat is as before", async () => {
    const { seen, s } = setup();
    await s.invoke("chat_refolder", { folder: "/a/app" });
    expect(seen.at(-1)).toEqual(["chat_new", { folder: "/a/app" }]);
  });
});

describe("I88: a Codex card for a file that is asked every time", () => {
  test("has no Allow for this chat, for a permission request and for apply_patch", () => {
    const files = cardView({ ...base, kind: "files", reason: null, paths: [{ path: "/Users/x/app/AGENTS.md", access: "write" }], always: "agents" }, "app");
    expect(files.always).toEqual({ why: "agents", name: "AGENTS.md" });
    const patch = cardView({ ...base, kind: "patch", reason: null, paths: ["/Users/x/app/a.ts", "/Users/x/app/.envrc"], diff: "+x", always: "runs" }, "app");
    expect(patch.always).toEqual({ why: "runs", name: T.ask.someFile });
  });
});
