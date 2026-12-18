import { describe, expect, it } from "vitest";
import { type Where, menuOpen, onEnter, parseSlash, rowOf } from "./slash.ts";

const codex: Where = { claude: false, folder: false, phase: "ready" };
const busy: Where = { claude: false, folder: false, phase: "busy" };
const claude: Where = { claude: true, folder: false, phase: "ready" };
const claudeBusy: Where = { ...claude, phase: "busy" };
const claudeFolder: Where = { ...claude, folder: true };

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
  it("only a folder chat of Claude is closed (R7); busy beats ok; the same for both engines", () => {
    expect(rowOf(codex)).toBe("ok");
    expect(rowOf(busy)).toBe("busy");
    expect(rowOf({ ...codex, phase: "other" })).toBe("busy");
    expect(rowOf({ ...codex, phase: "starting" })).toBe("starting");
    expect(rowOf(claude)).toBe("ok");
    expect(rowOf(claudeBusy)).toBe("busy");
    expect(rowOf({ ...claude, phase: "starting" })).toBe("starting");
    expect(rowOf({ ...claude, phase: "other" })).toBe("busy");
    expect(rowOf(claudeFolder)).toBe("folder");
    expect(rowOf({ ...claudeFolder, phase: "busy" })).toBe("folder"); // the reason that lasts shows
    expect(rowOf({ ...codex, folder: true })).toBe("ok"); // Codex folder chats compact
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
  it("Claude: the exact command and the chosen row run, like Codex's", () => {
    for (const [t, a] of [["/compact", null], ["/compact", "compact"], ["/", "compact"], ["/com", "compact"], ["/Compact", null], ["/compact  ", null], ["/compact\n", null]] as const) {
      expect(onEnter(parseSlash(t), a, claude), t).toEqual({ kind: "run", name: "compact" });
    }
    expect(onEnter(parseSlash("/usr/bin"), null, claude).kind).toBe("send");
    expect(onEnter(parseSlash("hello"), null, claude).kind).toBe("send");
  });
  it("Claude: the command with text after it, or after leading spaces or a newline, is stopped with its own note (D1); Codex sends them", () => {
    for (const t of ["/compact keep notes", "/Compact focus on tests", " /compact", "\n/compact", "  /compact keep notes", "  \n /COMPACT"]) {
      expect(onEnter(parseSlash(t), null, claude), t).toEqual({ kind: "note", why: "args" });
      expect(onEnter(parseSlash(t), null, claudeBusy), t).toEqual({ kind: "note", why: "args" }); // nothing goes either way, so the reason is said at once
      expect(onEnter(parseSlash(t), null, codex).kind, t).toBe("send");
    }
    expect(onEnter(parseSlash(" /compacted"), null, claude)).toEqual({ kind: "note", why: "other" }); // another word: the general line
  });
  it("invisible characters before the / (NBSP, U+FEFF, U+200B, U+2060) are skipped like Rust does: still a command, in Claude chats only", () => {
    for (const c of ["\u00a0", "\ufeff", "\u200b", "\u2060"]) {
      for (const t of [`${c}/model opus`, `${c}/add-dir x`, ` ${c}/clear`]) {
        expect(parseSlash(t).any, t).toBe(true);
        expect(onEnter(parseSlash(t), null, claude), t).toEqual({ kind: "note", why: "other" });
        expect(onEnter(parseSlash(t), null, codex).kind, t).toBe("send");
      }
      expect(onEnter(parseSlash(`${c}/compact`), null, claude), c).toEqual({ kind: "note", why: "args" });
      expect(parseSlash(`${c}/usr/bin/x`).any, c).toBe(false);
      expect(parseSlash(`${c}hello /clear`).any, c).toBe(false);
    }
  });
  it("Claude: any other command-shaped first word is stopped with the general note; a path or ordinary text is sent", () => {
    for (const t of ["/clear", "/model opus", " /model opus", "\n/clear", "/add-dir ../x", "/a", "/1st", "/model\ufeffopus"]) {
      expect(onEnter(parseSlash(t), null, claude), t).toEqual({ kind: "note", why: "other" });
      expect(onEnter(parseSlash(t), null, claudeBusy), t).toEqual({ kind: "note", why: "other" });
      expect(onEnter(parseSlash(t), null, claudeFolder), t).toEqual({ kind: "note", why: "other" }); // a folder chat says the same for the other words
      expect(onEnter(parseSlash(t), null, codex).kind, t).toBe("send"); // Codex chats are unchanged
    }
    for (const t of ["/usr/bin/x", "//", "/", "/ hi", "please /clear", "hello"]) expect(onEnter(parseSlash(t), null, claude).kind, t).toBe("send");
  });
  it("Claude folder chat: /compact says it is not there yet, by the menu row or typed out; the text stays", () => {
    for (const [t, a] of [["/compact", null], ["/compact", "compact"], ["/", "compact"]] as const) {
      expect(onEnter(parseSlash(t), a, claudeFolder), t).toEqual({ kind: "note", why: "folder" });
    }
    expect(onEnter(parseSlash("/compact"), null, { ...claudeFolder, phase: "busy" })).toEqual({ kind: "note", why: "folder" });
    expect(onEnter(parseSlash("hello"), null, claudeFolder).kind).toBe("send");
  });
  it("Claude: busy or starting holds the command; a message is still a message", () => {
    expect(onEnter(parseSlash("/"), "compact", claudeBusy).kind).toBe("hold");
    expect(onEnter(parseSlash("/compact"), null, claudeBusy).kind).toBe("hold");
    expect(onEnter(parseSlash("/compact"), null, { ...claude, phase: "starting" }).kind).toBe("hold");
    expect(onEnter(parseSlash("hello"), null, claudeBusy).kind).toBe("send");
  });
  it("busy: the command does nothing and is not sent", () => {
    expect(onEnter(parseSlash("/"), "compact", busy).kind).toBe("hold");
    expect(onEnter(parseSlash("/compact"), null, busy).kind).toBe("hold");
    expect(onEnter(parseSlash("/compact"), null, { ...codex, phase: "other" }).kind).toBe("hold");
    expect(onEnter(parseSlash("/compact"), null, { ...codex, phase: "starting" }).kind).toBe("hold");
    expect(onEnter(parseSlash("hello"), null, busy).kind).toBe("send");
  });
});
