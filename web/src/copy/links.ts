// The words of the Links page (S34). Apart from strings.ts so that the main bundle does not carry them: only the Links
// chunk imports this file. The Links button's own label stays in `T.links.page`. `engine` is the engine that runs: "Codex" or "Claude".
import { T } from "./strings.ts";

const n = (count: number, one: string, many = `${one}s`) => `${count.toLocaleString("en-US")} ${count === 1 ? one : many}`;

export const L = {
  page: T.links.page,
  close: "Close Links",
  lead: (engine: string) => `${engine} suggests which memories and notes belong together, which repeat or disagree, and what might be out of date. Nothing changes until you choose.`,

  find: "Find links",
  finding: "Finding links…",
  cancel: "Cancel",
  cost: (engine: string, items: number) => `Runs ${engine} once on ${items} memories and notes. Counts toward your ${engine} usage limit.`,
  tooFew: "Needs at least 4 items",
  have: (memories: number, notes: number) => `You have ${n(memories, "memory", "memories")} and ${n(notes, "note")}.`,
  lastRun: (when: string, run: { items?: number; read?: number; of?: number }) =>
    `Last run ${when}${run.items === undefined ? "" : ` · ${n(run.items, "item")}`}${run.of === undefined ? "" : `. Read ${run.read} of ${run.of}. The rest were left out.`}`,
  lastFailed: (when: string, good?: string) => `Last run failed ${when}${good ? ` · last good run ${good}` : ""}`,
  leftOut: (count: number, engine: string) => {
    const other = engine === "Claude" ? "Codex" : "Claude";
    return count === 1
      ? `1 memory was left out. Its bot uses ${other}, so ${engine} doesn’t get it.`
      : `${count} memories were left out. Their bots use ${other}, so ${engine} doesn’t get them.`;
  },
  reading: (engine: string, items: number) => `${engine} is reading ${n(items, "item")}.`,
  wait: "Usually under a minute. You can leave this page.",

  failed: (engine: string) => `${engine} didn’t finish.`,
  kept: "Nothing was changed. The suggestions below are from the last run.",
  unchanged: "Nothing was changed.",
  tryAgain: "Try again",
  unread: "Couldn’t read your memories and notes.",
  /** why a run or a read failed, by the error's kind */
  reasons: { links_timeout: "The request timed out after 2 minutes.", links_failed: "Its reply couldn’t be used.", links_busy: "Another run has not ended yet.",
    links_stopped: "Codex stopped before it answered. Check your connection and usage limit, then click Try again.",
    links_few: "Needs at least 4 items.",
    not_installed: "Codex isn’t installed. Install the Codex CLI, then click Try again.",
    not_signed_in: "Codex isn’t signed in. Run codex login in Terminal, then click Try again.",
    wrong_version: "This Codex version isn’t supported. Update the app or switch to a supported Codex version, then click Try again.",
  } as Record<string, string | undefined>,
  /** the title of those three: the owner has to do something first */
  needsCodex: "Links needs Codex.",
  /** the title of `links_few` and `links_busy`: no engine was asked */
  notStarted: "Links didn’t start.",
  reason: "Something went wrong.",
  noCategory: "No category",
  unknownBot: "Unknown bot",
  fromLast: (when: string) => `From the last run, ${when}`,

  bot: "Bot",
  allBots: "All bots",
  scope: "Scope",
  scopes: { both: "Memory and notes", memory: "Memory", note: "Notes" },
  type: "Type",
  tabs: { all: "All", conflict: "Conflict", duplicate: "Duplicate", stale: "Stale", idea: "Ideas" },
  view: "View",
  views: { list: "Suggestions", map: "Map" },

  types: { conflict: "Conflict", duplicate: "Duplicate", stale: "Stale", idea: "Idea", related: "Related" },
  by: (engine: string) => `Suggested by ${engine}`,
  draftFrom: (count: number, kind: "memory" | "note" | "item", folder?: string) =>
    `Draft from ${n(count, kind, kind === "memory" ? "memories" : undefined)}${folder ? ` in ${folder}` : ""}`,
  dismiss: { conflict: "Dismiss conflict, keep both", duplicate: "Dismiss duplicate, keep both", stale: "Dismiss stale suggestion, keep both", idea: "Dismiss idea" },
  memory: "Memory",
  note: "Note",
  newMemory: "New memory",
  notSaved: "Not saved",
  allChats: "All chats",
  inNotes: (folder: string) => `Notes · ${folder}`,
  pinned: "Pinned",
  outside: "from file or web",
  readFirst: (engine: string, read: number, of: number) => `${engine} read the first ${read.toLocaleString("en-US")} of ${of.toLocaleString("en-US")} characters.`,
  openNote: "Open note",
  mayBeOld: "The memory may be out of date.",
  order: (engine: string) => `Conflicts first, then the rest by how sure ${engine} is`,
  more: { conflict: (k: number) => `Show ${n(k, "more conflict")}`, duplicate: (k: number) => `Show ${n(k, "more duplicate")}`, stale: (k: number) => `Show ${k} more stale`, idea: (k: number) => `Show ${n(k, "more idea")}` },
  related: (count: number) => (count === 1 ? "1 related link needs no action. It is on the map." : `${count} related links need no action. They are on the map.`),
  found: (count: number) => n(count, "suggestion"),

  map: "Map",
  mapLit: "Map: the picked suggestion is lit",
  mapGrouped: "Map, grouped",
  mapOf: (group: string) => `Map: ${group}`,
  allGroups: "All groups",
  mapName: "Map of suggested links",
  groupsName: "Map of groups",
  draft: "Draft",
  legendOutside: "From file or web",
  legendDraft: "Draft idea",
  legendNote: (engine: string) => `All links are ${engine} suggestions`,
  items: (count: number) => n(count, "item"),
  openGroup: (group: string, count: number) => `${group}, ${n(count, "item")}. Open`,
  hidden: (count: number) => (count === 1 ? "1 item with no links is hidden" : `${count} items with no links are hidden`),
  groups: (items: number, groups: number, canOpen: boolean) => `${n(items, "item")} in ${n(groups, "group")}.${canOpen ? " Open a group to see its items and links." : ""}`,

  few: "Too few items to link",
  fewHow: "Links need at least 4 memories or notes. Add memories from a chat or on the Memory page, or write a note, then come back.",
  never: "No suggestions yet",
  neverHow: (engine: string) => `Find links asks ${engine} to compare your memories and notes. It runs only when you press the button.`,
  looking: "Looking for links",
  lookingHow: (engine: string) => `Your memories and notes are on the map. Suggestions appear here when ${engine} is done; nothing is changed.`,
  none: "No links found",
  nothingToReview: "Nothing to review",
  noneHow: (items: number) => `Nothing in your ${items} memories and notes looks repeated, in conflict or out of date. Run it again after you add more.`,
  allDismissed: "No suggestions left",
  allDismissedHow: "You dismissed them all. Your memories and notes did not change. Find links again to look once more.",
  noMatch: "No suggestions match these filters.",
};
