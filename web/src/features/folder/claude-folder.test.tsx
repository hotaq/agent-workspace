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
  test("Write: the content, its line count, no sign; the file is named; scope is this file", () => {
    const v = cardView(write({ new: part("one\ntwo"), all: false }), "app");
    expect(v).toMatchObject({ title: T.ask.writeIn("app"), rows: [[T.ask.file, "/Users/x/app/src/a.ts"]], why: null, kind: "file", always: undefined });
    expect(v.blocks).toEqual([{ label: T.ask.content(2, null), text: "one\ntwo", sign: "", cut: null, hidden: null }]);
  });
  test("Edit: old text with - and new text with + on every line; replace_all says so", () => {
    const shown = { old: part("a\nb\n"), new: part("c"), all: false };
    const v = cardView(write(shown), "app");
    expect(v.title).toBe(T.ask.editIn("app"));
    expect(v.blocks!.map((b) => [b.label, b.text])).toEqual([[T.ask.oldText, "- a\n- b"], [T.ask.newText, "+ c"]]);
    expect(cardView(write({ ...shown, all: true }), "app").blocks![0]!.label).toBe(T.ask.oldTextAll);
  });
  test("a cut is said in words, with what was left out; the content label then carries the whole size", () => {
    const v = cardView(write({ new: part("x", { lines: 900, bytes: 40_000, cutLines: 700, cutBytes: 30_000 }), all: false }), "app");
    expect(v.blocks![0]).toMatchObject({ label: T.ask.content(900, "39.1 KB"), cut: T.ask.cut(700, "29.3 KB") });
    expect(cardView(write({ new: part("x", { cutBytes: 2048 }), all: false }), "app").blocks![0]!.cut).toBe(T.ask.cutBytes("2 KB"));
  });
  test("characters the screen would not show are said in words (they come as ⟨U+XXXX⟩ from Rust)", () => {
    const v = cardView(write({ new: part("a⟨U+202E⟩b⟨U+200B⟩c", { hidden: 2 }), all: false }), "app");
    expect(v.blocks![0]!.hidden).toBe(T.ask.hidden(2));
    expect(T.ask.hidden(1)).toContain("1 hidden character,");
    expect(cardView(write({ new: part("plain"), all: false }), "app").blocks![0]!.hidden).toBeNull();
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
  const render = (card: Card) => {
    const host = document.createElement("div");
    document.body.append(host);
    act(() => createRoot(host).render(<AskCard view={cardView(card, "app")} more={0} focus={false} onAnswer={vi.fn()} />));
    return host;
  };
  test("shows the blocks and the cut line; an always-asked file has no Allow for this chat and its own note", () => {
    const host = render(write({ new: part("hello", { cutLines: 3, cutBytes: 30 }), all: false }, "agents"));
    expect(host.querySelector("pre")!.textContent).toBe("hello");
    expect(host.querySelector(".ask-cut")!.textContent).toBe(T.ask.cut(3, "30 B"));
    expect([...host.querySelectorAll(".ask-btns button")].map((b) => b.textContent)).toEqual([T.ask.decline, T.ask.once]);
    expect(host.querySelector(".ask-note")!.textContent).toBe(T.ask.noteAlways.agents("a.ts"));
  });
  test("the hidden-characters line comes before the cut line", () => {
    const host = render(write({ new: part("x", { hidden: 3, cutLines: 1, cutBytes: 5 }), all: false }));
    expect([...host.querySelectorAll(".ask-cut")].map((n) => n.textContent)).toEqual([T.ask.hidden(3), T.ask.cut(1, "5 B")]);
  });
  test("a Codex card puts its notes under the raw text and before the quote", () => {
    const host = render({ ...base, kind: "patch", reason: "why not", paths: ["/a/b"], diff: "+x⟨U+001B⟩", hidden: 1, cutLines: 4, cutBytes: 300 });
    expect([...host.querySelectorAll(".ask-seen")].map((n) => n.textContent)).toEqual([T.ask.hidden(1), T.ask.cut(4, "300 B", "Codex will write")]);
    expect(host.querySelector(".ask-raw + .ask-seen")).not.toBeNull();
    expect(host.querySelector(".ask-seen + .ask-seen + .why")).not.toBeNull();
    expect(host.querySelector(".ask-raw .diff")!.textContent).toContain("⟨U+001B⟩");
    expect(render({ ...base, kind: "mcp", server: "s", tool: "t", arguments: "{}" }).querySelector(".ask-seen")).toBeNull();
  });
  test("an ordinary Claude write still offers Allow for this chat", () => {
    const host = render(write({ new: part("hello"), all: false }));
    expect([...host.querySelectorAll(".ask-btns button")].map((b) => b.textContent)).toEqual([T.ask.decline, T.ask.once, T.ask.chat]);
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
