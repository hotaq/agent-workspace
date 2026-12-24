// The words of the Links page (S34). Apart from strings.ts so that the main bundle does not carry them: only the Links
// chunk imports this file. The Links button's own label stays in `T.links.page`. `engine` is the engine that runs: "Codex" or "Claude".
import { T } from "./strings.ts";

const n = (count: number, one: string, many = `${one}s`) => `${count.toLocaleString("en-US")} ${count === 1 ? one : many}`;

export const L = {
  page: T.links.page,
  close: "Close Links",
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
  reread: "Couldn’t read your memories and notes again.",
  rereadHow: "This map may be out of date. Nothing was changed.",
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

  bot: "Bot",
  allBots: "All bots",
  scope: "Scope",
  scopes: { both: "Memory and notes", memory: "Memory", note: "Notes" },
  type: "Type",
  tabs: { all: "All", conflict: "Conflict", duplicate: "Duplicate", stale: "Stale", idea: "Ideas" },

  types: { conflict: "Conflict", duplicate: "Duplicate", stale: "Stale", idea: "Idea", related: "Related" },
  by: (engine: string) => `Suggested by ${engine}`,
  draftFrom: (count: number, kind: "memory" | "note" | "item", folder?: string) =>
    `Draft from ${n(count, kind, kind === "memory" ? "memories" : undefined)}${folder ? ` in ${folder}` : ""}`,
  back: "Back to map",
  dismiss: { conflict: "Dismiss, keep both", duplicate: "Dismiss, keep both", stale: "Dismiss, keep both", idea: "Dismiss idea" },
  dismissedBoth: "Dismissed. Both are kept.",
  dismissedIdea: "Dismissed the idea. Nothing was saved.",
  undo: "Undo",
  undone: "Undone.",
  stopped: "Stopped. Nothing was changed.",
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
  found: (count: number) => n(count, "suggestion"),

  mapName: "Map of suggested links",
  suggestions: "Suggestions",
  /** how a screen reader names a suggestion's label */
  named: (type: string, texts: string[]) => `${type}: ${texts.join(" and ")}`,
  ideas: "Ideas, not saved",
  dots: (count: number) => `${count.toLocaleString("en-US")} more with no links`,
  items: (count: number) => n(count, "item"),
  relatedNote: (count: number) => (count === 1 ? "1 related link needs no action." : `${count} related links need no action.`),
  dropped: (count: number) =>
    count === 1 ? "1 suggestion is gone because its items changed, were deleted or stopped being shared after the last run."
      : `${count} suggestions are gone because their items changed, were deleted or stopped being shared after the last run.`,
  /** a label at one end of a link whose line is not drawn: where the other end is */
  end: {
    with: (place: string) => `with ${place}`,
    newer: (place: string) => `newer in ${place}`,
    older: (place: string) => `older in ${place}`,
    inDraft: "used in a draft",
    from: (count: number) => `from ${n(count, "item")}`,
  },

  few: "Too few items to link",
  fewHow: "Links need at least 4 memories or notes. Add memories from a chat or on the Memory page, or write a note, then come back.",
  never: "No suggestions yet",
  neverHow: (engine: string) => `Find links asks ${engine} to compare your memories and notes. It runs only when you press the button.`,
  none: "No links found",
  nothingToReview: "Nothing to review",
  noneHow: (items: number) => `Nothing in your ${items} memories and notes looks repeated, in conflict or out of date. Run it again after you add more.`,
  changed: "Your items changed",
  changedHow: "Memories or notes were edited or deleted since the last run, so its suggestions no longer apply. Click Find links again.",
  allDismissed: "No suggestions left",
  allDismissedHow: "You dismissed them all. Your memories and notes did not change. Find links again to look once more.",
  noMatch: "No suggestions match these filters.",
  clearFilters: "Clear filters",
};
