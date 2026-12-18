// S19: the `/` commands of the chat box. Pure logic (no React, no Tauri): what the box's text means, and what Enter does.
// The rules are the owner's (S19-slash-menu): the menu opens only when the whole box is "/" and letters; anything that is
// not exactly a command is a normal message, so a path like /usr/bin is never blocked.

export const COMMANDS = ["compact"] as const;
export type CommandName = (typeof COMMANDS)[number];

export type Slash = {
  /** the letters after "/" while the whole box is just that ("/", "/com"); null once there is anything else (a space, a second "/", text before it) */
  typed: string | null;
  /** the commands that start with `typed`, in list order; none when `typed` is null or nothing matches */
  matches: CommandName[];
  /** the box starts with "/<command>" as its first word (case ignored); `args` is the rest, trimmed ("" for the bare command) */
  run: { name: CommandName; args: string } | null;
  /** like `run`, but leading spaces and newlines are ignored: the rule the Rust side uses to refuse a raw "/compact" in a Claude chat */
  lead: CommandName | null;
  /** the first word looks like a command of the Claude CLI, whatever its name (`/clear`, `/model`, `/1st`): the rule of Rust's `is_slash_command`, which refuses such a message in a Claude chat */
  any: boolean;
};

/** Rust `is_slash_command` (Lead's rule, Security I27): skip white space and invisible format characters (U+FEFF, U+200B, U+2060: Unicode `Cf`); if the next character is `/`,
 *  the name is the run of ASCII letters, digits or `_ - . :` right after it. It is a command when the name is not empty and the character after the name is not `/`
 *  (so `/usr/bin/x`, `//`, `/` and `/ hi` are plain text; `/clear`, `/model opus`, `/model<U+FEFF>opus`, `/1st` are commands). The CLI would RUN such a first word in a Claude chat, so none of it may go out as text */
const COMMAND_SHAPED = /^[\p{White_Space}\p{Cf}]*\/([A-Za-z0-9_.:-]+)(\/)?/u;
const commandShaped = (text: string) => {
  const m = COMMAND_SHAPED.exec(text); // the name is greedy and the slash optional, so there is no backtracking to a shorter name
  return !!m && !m[2];
};

const NONE: Slash = { typed: null, matches: [], run: null, lead: null, any: false };

export function parseSlash(text: string): Slash {
  const first = /^[\p{White_Space}\p{Cf}]*\/([a-z]+)(?=\s|$)/iu.exec(text)?.[1].toLowerCase(); // spaces and invisible format characters (U+FEFF, U+200B, U+2060) before the / are skipped, as in Rust
  const lead = COMMANDS.find((c) => c === first) ?? null;
  const any = commandShaped(text);
  if (!text.startsWith("/")) return lead || any ? { ...NONE, lead, any } : NONE; // "/" must be the first character for the menu and Codex; only Claude looks past spaces
  const typed = /^\/([a-z]*)$/i.exec(text)?.[1] ?? null;
  const word = /^\/([a-z]+)(?=\s|$)/i.exec(text)?.[1].toLowerCase();
  const name = COMMANDS.find((c) => c === word);
  return {
    typed,
    matches: typed === null ? [] : COMMANDS.filter((c) => c.startsWith(typed.toLowerCase())),
    run: name ? { name, args: text.slice(1 + name.length).trim() } : null,
    lead,
    any,
  };
}

/** The menu shows while the box is "/" + letters that start a command, unless Esc closed it for this text */
export const menuOpen = (s: Slash, dismissed: boolean) => !dismissed && s.matches.length > 0;

/** What the chat is doing, for the command's row. `folder`: a Claude chat that works in a folder (its CLI runs with `--disable-slash-commands`, so `/compact` is not open there yet, S25 R7) */
export type Where = { claude: boolean; folder: boolean; phase: "ready" | "busy" | "starting" | "other" };

export type Row = "ok" | "busy" | "starting" | "folder";
/** The row's state: a folder chat has no `/compact` yet (Codex chats have none of the folder kind); a running reply or a chat that is still starting makes it wait */
export const rowOf = (w: Where): Row => (w.claude && w.folder ? "folder" : w.phase === "ready" ? "ok" : w.phase === "starting" ? "starting" : "busy");

/** Why Claude's Enter sends nothing and says so: `other` any other `/word` (the CLI would run it), `folder` `/compact` in a folder chat, `args` `/compact` with text after it or spaces before it (D1: Rust writes the bare command only) */
export type NoteWhy = "other" | "folder" | "args";

export type Enter =
  | { kind: "send" } // a normal message (the usual Enter)
  | { kind: "run"; name: CommandName } // run the command (Codex, and Claude outside folder chats)
  | { kind: "note"; why: NoteWhy } // Claude: send nothing, say why (the text stays in the box)
  | { kind: "hold" }; // a reply is running (or the chat is starting): do nothing, send nothing

/**
 * What Enter does. `active`: the menu's selected command when the menu is open, else null.
 * A selected menu row runs; with no menu the text must be exactly the command (Esc closed the menu, or it was typed out).
 * In Claude the command word with arguments, or after leading spaces or newlines, is stopped too (`args`), so a raw "/compact …" never goes to Claude as a message; so is any other command-shaped first word (`any`).
 */
export function onEnter(s: Slash, active: CommandName | null, w: Where): Enter {
  if (w.claude && active === null && s.lead === null && s.any) return { kind: "note", why: "other" }; // any other /word: the CLI would run it
  const exact = s.run !== null && s.run.args === "";
  const name = active ?? (w.claude ? s.lead : exact ? s.run?.name ?? null : null);
  if (name === null) return { kind: "send" };
  const row = rowOf(w);
  if (row === "folder") return { kind: "note", why: "folder" };
  if (w.claude && active === null && !exact) return { kind: "note", why: "args" }; // `/compact text` or ` /compact`: nothing goes, the text stays
  return row === "ok" ? { kind: "run", name } : { kind: "hold" };
}
