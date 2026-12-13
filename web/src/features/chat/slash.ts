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
};

const NONE: Slash = { typed: null, matches: [], run: null, lead: null };

export function parseSlash(text: string): Slash {
  const first = /^\/([a-z]+)(?=\s|$)/i.exec(text.trimStart())?.[1].toLowerCase();
  const lead = COMMANDS.find((c) => c === first) ?? null;
  if (!text.startsWith("/")) return lead ? { ...NONE, lead } : NONE; // "/" must be the first character for the menu and Codex; only Claude looks past spaces
  const typed = /^\/([a-z]*)$/i.exec(text)?.[1] ?? null;
  const word = /^\/([a-z]+)(?=\s|$)/i.exec(text)?.[1].toLowerCase();
  const name = COMMANDS.find((c) => c === word);
  return {
    typed,
    matches: typed === null ? [] : COMMANDS.filter((c) => c.startsWith(typed.toLowerCase())),
    run: name ? { name, args: text.slice(1 + name.length).trim() } : null,
    lead,
  };
}

/** The menu shows while the box is "/" + letters that start a command, unless Esc closed it for this text */
export const menuOpen = (s: Slash, dismissed: boolean) => !dismissed && s.matches.length > 0;

/** What the chat is doing, for the command's row */
export type Where = { claude: boolean; phase: "ready" | "busy" | "starting" | "other" };

export type Row = "ok" | "busy" | "starting" | "claude";
/** The row's state: Claude has no `/compact` yet; a running reply or a chat that is still starting makes it wait */
export const rowOf = (w: Where): Row => (w.claude ? "claude" : w.phase === "ready" ? "ok" : w.phase === "starting" ? "starting" : "busy");

export type Enter =
  | { kind: "send" } // a normal message (the usual Enter)
  | { kind: "run"; name: CommandName } // run the Codex command
  | { kind: "note" } // Claude: send nothing, say it isn't available
  | { kind: "hold" }; // a reply is running (or the chat is starting): do nothing, send nothing

/**
 * What Enter does. `active`: the menu's selected command when the menu is open, else null.
 * A selected menu row runs; with no menu the text must be exactly the command (Esc closed the menu, or it was typed out).
 * In Claude the command word with arguments, or after leading spaces or newlines, is stopped too, so a raw "/compact …" never goes to Claude as a message.
 */
export function onEnter(s: Slash, active: CommandName | null, w: Where): Enter {
  const name = active ?? (w.claude ? s.lead : s.run && s.run.args === "" ? s.run.name : null);
  if (name === null) return { kind: "send" };
  const row = rowOf(w);
  return row === "claude" ? { kind: "note" } : row === "ok" ? { kind: "run", name } : { kind: "hold" };
}
