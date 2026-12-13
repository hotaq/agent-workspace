import { describe, expect, it } from "vitest";
import { type Where, menuOpen, onEnter, parseSlash, rowOf } from "./slash.ts";

const codex: Where = { claude: false, phase: "ready" };
const busy: Where = { claude: false, phase: "busy" };
const claude: Where = { claude: true, phase: "ready" };

describe("parseSlash", () => {
  it("opens for / and for the start of a command", () => {
    expect(parseSlash("/")).toEqual({ typed: "", matches: ["compact"], run: null, lead: null, any: false });
    expect(parseSlash("/c").matches).toEqual(["compact"]);
    expect(parseSlash("/com").typed).toBe("com");
    expect(parseSlash("/COM").matches).toEqual(["compact"]);
  });
  it("the bare command is both a match and a run", () => {
    expect(parseSlash("/compact")).toEqual({ typed: "compact", matches: ["compact"], run: { name: "compact", args: "" }, lead: "compact", any: true });
    expect(parseSlash("/Compact").run).toEqual({ name: "compact", args: "" });
  });
  it("trailing space or newline still runs; arguments are kept apart and close the menu", () => {
    expect(parseSlash("/compact  ").run?.args).toBe("");
    expect(parseSlash("/compact\n").run?.args).toBe("");
    const s = parseSlash("/compact focus on tests");
    expect(s.run).toEqual({ name: "compact", args: "focus on tests" });
    expect(s.typed).toBeNull();
    expect(s.matches).toEqual([]);
  });
  it("lead: the command word counts after leading spaces and newlines too (Claude's guard), but never opens the menu or runs", () => {
    for (const t of [" /compact", "\n/compact", "  \n\t/COMPACT", " /compact with notes", "/compact"]) expect(parseSlash(t).lead, t).toBe("compact");
    for (const t of [" /compacted", " /usr/bin", "hi /compact", " compact", "", " "]) expect(parseSlash(t).lead, t).toBeNull();
    for (const t of [" /compact", "\n/compact"]) {
      const s = parseSlash(t);
      expect([s.typed, s.matches, s.run], t).toEqual([null, [], null]);
    }
  });
  it("any: the same table as Rust's only_a_command_shaped_first_word_is_a_slash_command (claude_tests.rs)", () => {
    for (const t of ["/compact", " /Compact now", "\n/COMPACT\nx", "/clear", "/plugin:cmd arg", "/a", "/model opus", "/add-dir ../x", "/x_1.y", "/model\ufeffopus", "/1st", "/.hidden", "/clear,"]) expect(parseSlash(t).any, t).toBe(true);
    for (const t of ["please /compact", "", "/", "/ clear", "//", "/usr/bin/x", "/usr/bin", "/ hi", "text\n/clear", "/คำ", "/é"]) expect(parseSlash(t).any, t).toBe(false);
  });
  it("no match closes the menu and is no command", () => {
    for (const t of ["/x", "/compactx", "/co mpact", "/usr/bin/env ls", "/usr", "/compact-foo", "/compact.", "/c0"]) {
      const s = parseSlash(t);
      expect(s.matches, t).toEqual([]);
      expect(s.run, t).toBeNull();
    }
  });
  it("/ must be the first character of the box", () => {
    for (const t of ["", " /compact", "a /compact", "hello\n/compact", "see /co", "คำ /compact"]) {
      const { typed, matches, run } = parseSlash(t); // `lead` (Claude's guard) is tested apart
      expect({ typed, matches, run }, t).toEqual({ typed: null, matches: [], run: null });
    }
  });
  it("Thai or other letters after / are plain text", () => {
    expect(parseSlash("/คำสั่ง")).toEqual({ typed: null, matches: [], run: null, lead: null, any: false });
  });
  it("menuOpen: a match and not dismissed", () => {
    expect(menuOpen(parseSlash("/c"), false)).toBe(true);
    expect(menuOpen(parseSlash("/c"), true)).toBe(false);
    expect(menuOpen(parseSlash("/zzz"), false)).toBe(false);
    expect(menuOpen(parseSlash("hello"), false)).toBe(false);
  });
});

describe("rowOf", () => {
  it("claude beats busy; busy beats ok", () => {
    expect(rowOf(codex)).toBe("ok");
    expect(rowOf(busy)).toBe("busy");
    expect(rowOf({ claude: false, phase: "other" })).toBe("busy");
    expect(rowOf({ claude: false, phase: "starting" })).toBe("starting");
    expect(rowOf({ claude: true, phase: "starting" })).toBe("claude");
    expect(rowOf(claude)).toBe("claude");
    expect(rowOf({ claude: true, phase: "busy" })).toBe("claude");
  });
});

describe("onEnter", () => {
  it("a normal message and a path are sent", () => {
    for (const t of ["hello", "/usr/bin/env ls", "/unknown", "/", "/com", "say /compact", "/compact now please"]) {
      expect(onEnter(parseSlash(t), null, codex).kind, t).toBe("send");
    }
  });
  it("the selected menu row runs, even for a partial word", () => {
    expect(onEnter(parseSlash("/"), "compact", codex)).toEqual({ kind: "run", name: "compact" });
    expect(onEnter(parseSlash("/com"), "compact", codex)).toEqual({ kind: "run", name: "compact" });
  });
  it("with the menu closed only the exact command runs", () => {
    expect(onEnter(parseSlash("/compact"), null, codex)).toEqual({ kind: "run", name: "compact" });
    expect(onEnter(parseSlash("/compact "), null, codex)).toEqual({ kind: "run", name: "compact" });
    expect(onEnter(parseSlash("/com"), null, codex).kind).toBe("send");
  });
  it("Codex: the command with arguments is a normal message", () => {
    expect(onEnter(parseSlash("/compact keep notes"), null, codex).kind).toBe("send");
  });
  it("Claude: nothing is sent, with or without arguments, with the menu or without", () => {
    for (const [t, a] of [["/compact", null], ["/compact", "compact"], ["/", "compact"], ["/compact keep notes", null], ["/Compact", null]] as const) {
      expect(onEnter(parseSlash(t), a, claude).kind, t).toBe("note");
    }
    expect(onEnter(parseSlash("/usr/bin"), null, claude).kind).toBe("send");
    expect(onEnter(parseSlash("hello"), null, claude).kind).toBe("send");
  });
  it("Claude: leading spaces or a newline before /compact are stopped too; Codex sends them as a normal message", () => {
    for (const t of [" /compact", "\n/compact", "  /compact keep notes"]) {
      expect(onEnter(parseSlash(t), null, claude).kind, t).toBe("note");
      expect(onEnter(parseSlash(t), null, codex).kind, t).toBe("send");
    }
    expect(onEnter(parseSlash(" /compacted"), null, claude)).toEqual({ kind: "note", name: null }); // another word: the general line, not the /compact one
  });
  it("invisible characters before the / (NBSP, U+FEFF, U+200B, U+2060) are skipped like Rust does: still a command, in Claude chats only", () => {
    for (const c of ["\u00a0", "\ufeff", "\u200b", "\u2060"]) {
      for (const t of [`${c}/model opus`, `${c}/add-dir x`, ` ${c}/clear`]) {
        expect(parseSlash(t).any, t).toBe(true);
        expect(onEnter(parseSlash(t), null, claude), t).toEqual({ kind: "note", name: null });
        expect(onEnter(parseSlash(t), null, codex).kind, t).toBe("send");
      }
      expect(onEnter(parseSlash(`${c}/compact`), null, claude), c).toEqual({ kind: "note", name: "compact" });
      expect(parseSlash(`${c}/usr/bin/x`).any, c).toBe(false);
      expect(parseSlash(`${c}hello /clear`).any, c).toBe(false);
    }
  });
  it("Claude: any other command-shaped first word is stopped with the general note; a path or ordinary text is sent", () => {
    for (const t of ["/clear", "/model opus", " /model opus", "\n/clear", "/add-dir ../x", "/a", "/1st", "/model\ufeffopus"]) {
      expect(onEnter(parseSlash(t), null, claude), t).toEqual({ kind: "note", name: null });
      expect(onEnter(parseSlash(t), null, { claude: true, phase: "busy" }), t).toEqual({ kind: "note", name: null });
      expect(onEnter(parseSlash(t), null, codex).kind, t).toBe("send"); // Codex chats are unchanged
    }
    for (const t of ["/usr/bin/x", "//", "/", "/ hi", "please /clear", "hello"]) expect(onEnter(parseSlash(t), null, claude).kind, t).toBe("send");
    expect(onEnter(parseSlash(" /compact"), null, claude)).toEqual({ kind: "note", name: "compact" }); // /compact keeps its own line
  });
  it("busy: the command does nothing and is not sent", () => {
    expect(onEnter(parseSlash("/"), "compact", busy).kind).toBe("hold");
    expect(onEnter(parseSlash("/compact"), null, busy).kind).toBe("hold");
    expect(onEnter(parseSlash("/compact"), null, { claude: false, phase: "other" }).kind).toBe("hold");
    expect(onEnter(parseSlash("/compact"), null, { claude: false, phase: "starting" }).kind).toBe("hold");
    expect(onEnter(parseSlash("hello"), null, busy).kind).toBe("send");
  });
});
