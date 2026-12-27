// The words of the Links page (S34). Apart from strings.ts so that the main bundle does not carry them: only the Links
// chunk imports this file. The Links button's own label stays in `T.links.page`. `engine` is the engine that runs: "Codex" or "Claude".
import { DEFAULT_BOT } from "../features/bots/listing.ts";
import { T } from "./strings.ts";

const n = (count: number, one: string, many = `${one}s`) => `${count.toLocaleString("en-US")} ${count === 1 ? one : many}`;
const list = (names: string[]) => (names.length < 2 ? names.join("") : `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`);
/** the line after a change, without the memory's text */
const DID = { added: "Added a memory", edited: "Edited a memory", merged: "Merged two memories" };

/** who reads a note, by name. Only Default is on two engines, so only it says which chats, and only when not both read
 * alike. `engines`: after every name, for those a text newly reaches */
const readers = (all: { agent: string; name: string; engine: string; level: "relevant" | "always" | null }[], engines = false) => {
  const by = new Map<string, { agent: string; name: string; always: boolean; on: string[] }>();
  for (const r of all) {
    const key = `${r.agent} ${r.level}`;
    const one = by.get(key) ?? { agent: r.agent, name: r.name, always: r.level === "always", on: [] };
    one.on.push(r.engine === "claude" ? "Claude" : "Codex");
    by.set(key, one);
  }
  return list([...by.values()].map((r) => engines ? `${r.name} (${r.on.join(" and ")}${r.always ? ", always" : ""})`
    : `${r.name}${r.agent === DEFAULT_BOT && r.on.length === 1 ? ` in ${r.on[0]} chats` : ""}${r.always ? " (always)" : ""}`));
};
type Readers = Parameters<typeof readers>[0];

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
    /** both ends under the same heading: these words, then the start of the other item's text */
    same: { with: "with", newer: "newer:", older: "older:" },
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
  changedHow: "Memories or notes were edited, deleted or stopped being shared since the last run, so its suggestions no longer apply. Click Find links again.",
  allDismissed: "No suggestions left",
  allDismissedHow: "You dismissed them all. Your memories and notes did not change. Find links again to look once more.",
  noMatch: "No suggestions match these filters.",
  clearFilters: "Clear filters",
  allDone: "No suggestions left",
  allDoneHow: "Find links again to look once more.",

  keepThis: "Keep this one",
  deleteMemory: "Delete memory",
  openMemory: "Open memory",
  addMemory: "Add memory",
  edit: "Edit…",
  editBoth: "Edit both into one memory",
  /** a button's whole name has the text it is about */
  about: (button: string, text: string) => `${button}: ${text}`,
  willKeep: "Will be kept",
  willDelete: "Will be deleted",
  willSave: "Will be saved",
  willRead: (bot?: string) => (bot ? `Only ${bot} will read it.` : "All chats will read it."),
  keepingDeletes: "Keeping one deletes the other.",
  pinMoves: "The pin moves to the one you keep.",
  youChoose: "You read the text and choose who reads it before it is saved.",
  /** why a card of an All chats memory and a bot's offers so little */
  why: {
    reads: "Every chat reads the All chats memory, so this card can’t delete it. Change it on the Memory page.",
    keeps: (bot: string) => `${bot} also reads the All chats memory, so it still has this.`,
    newer: "Every chat reads the old memory, so this card can’t delete it. Change it on the Memory page.",
    tagged: "The All chats memory is from a file or the web, so this card deletes neither. Check it on the Memory page.",
  },
  ask: {
    tagged: "Delete this memory and keep the one from a file or web?",
    taggedWhy: "The one you keep may hold text somebody else wrote. It keeps its “from file or web” tag.",
    pinStays: "The pin does not move to it.",
    beside: "Delete this memory? Not everyone who reads it can read the note.",
    bots: (names: string[]) => `${list(names)} can read this memory but not the note. ${names.length === 1 ? "It loses" : "They lose"} this text.`,
    limited: "The note is limited to some engines or chats. Others that read this memory lose this text.",
    unknown: "Thoth couldn’t check who can read the note. Some bots may lose this text.",
    moved: "Who can read the note changed while you were deciding. Nothing was deleted. Read the new list.",
  },
  canUndo: "You can undo this until you leave this page.",
  heading: { both: "Edit both into one memory", idea: "Edit the new memory", one: "Edit the memory" },
  whoReads: "Who reads it",
  choose: "Choose…",
  effect: {
    empty: "Write the text to save.",
    sameTagged: "Same text as the old memory, so it keeps its “from file or web” tag.",
    draftTagged: (engine: string) => `This is ${engine}’s text. It may hold text from a note, a file or the web, so it is saved with the tag “from file or web”.`,
    draft: (engine: string) => `This is ${engine}’s text, saved as a suggested memory.`,
    yours: "You changed the text, so it is saved as yours, without a “from file or web” tag.",
    chooseWho: "Choose who reads it to save.",
    more: (bot: string) => `Every chat will read this, not only ${bot}.`,
    fewer: (bot: string) => `Only ${bot} will read this. All other chats lose it.`,
    every: "Every chat will read this.",
    only: (bot: string) => `Only ${bot} will read this.`,
    pinMoves: "The pin moves to it.",
    pinStays: "The pin does not move to it.",
  },
  save: "Save",
  saveDeleting: (count: number) => `Save and delete ${n(count, "memory", "memories")}`,
  discardAsk: "Discard your text?",
  keepEditing: "Keep editing",
  discard: "Discard",

  did: (line: { did: "deleted" | "added" | "edited" | "merged"; note?: boolean; stale: boolean; text: string; pinLeft: boolean }) =>
    line.note ? `${line.did === "merged" ? "Merged two notes and deleted" : "Deleted a note:"} “${line.text}”` : `${line.did === "deleted" ? (line.stale ? "Deleted a stale memory" : "Deleted a memory") : DID[line.did]}: “${line.text}”${line.pinLeft ? ". It was pinned. The pin did not move." : ""}`,
  /** `did` of the change before the one that can't be undone */
  before: (did: string) => `Before that: ${did[0].toLowerCase()}${did.slice(1)}`,
  cantUndo: {
    edited: "Can’t undo: that memory was edited since then. Nothing was changed, your edit stays.",
    deleted: "Can’t undo: that memory was deleted since then. Nothing was changed.",
    back: "Can’t undo: the deleted memory is back already. Nothing was changed.",
    bot: "Can’t undo: the bot this memory belonged to was deleted. Nothing was changed.",
  } as Record<string, string>,
  /** the step stays: Undo can be pressed again */
  undoFailed: (kind: string) =>
    kind === "memory_full" || kind === "memory_store_full" ? "Couldn’t undo: there’s no room for the memory now. Nothing was changed. Going to the Memory page to make room ends this Undo."
      : kind === "memory_pin_limit" ? "Couldn’t undo: too many memories are pinned now. Nothing was changed. Going to the Memory page to unpin one ends this Undo."
      : "Couldn’t undo. Nothing was changed. Press Undo to try again.",
  /** the card was built on something that is no longer there as read. Without `what` it can't be told which */
  lost: (how: "edited" | "deleted" | "moved", what?: "memory" | "note", text?: string) =>
    how === "moved" ? `${what ? `Who sees “${text}”, or its category, changed after the run.` : "Who sees a note on this card changed after the run."} Nothing was changed. Find links again.`
      : `${what ? `This ${what} was ${how} after the run: “${text}”.` : "Something on this card was changed after the run."} Nothing was changed. Find links again to compare the new text.`,
  pinLimit: "Too many memories are pinned there now. Nothing was changed.",

  /** a change of two notes (PR 6) */
  notes: {
    keepThis: "Keep this one…",
    editBoth: "Edit both into one note",
    deleteTitle: (title: string) => `Delete “${title}”?`,
    saveTitle: (gone: string) => `Save the new text and delete “${gone}”?`,
    stays: (kept: string) => `“${kept}” stays as it is.`,
    gets: (kept: string) => `“${kept}” gets the new text.`,
    lostText: (all: Readers) => `Can no longer read the deleted text: ${readers(all)}.`,
    lostKept: (kept: string, all: Readers) => `Can no longer read “${kept}”: ${readers(all)}.`,
    unshared: (kept: string) => `“${kept}” becomes “Not shared”. To share it again, use “Who sees it” in Notes.`,
    gained: (from: string, all: Readers) => (all.length ? `Will newly read the text of “${from}”: ${readers(all, true)}.` : "Nobody new will read the text."),
    only: (into: string, from: string, all: Readers) => `${readers(all)} can read more of “${into}” than of “${from}”, so the new text starts as not shared.`,
    links: (count: number | null) =>
      count === null ? "Can’t count the notes that link to the deleted one. Those links may stop working."
        : count === 1 ? "1 note links to the deleted one. That link stops working."
        : `${count >= 50 ? "50 or more" : count} notes link to the deleted one. Those links stop working.`,
    fromStart: (engine: string) => `${engine} read only the start of each note. Read the full text here.`,
    moved: "Nothing was deleted. Something about these notes changed. Check again.",
    // "Edit both" edits the text only, so the Notes page's words do not fit what is wrong elsewhere in a note
    tooBig: "This note would be over 128 KB, or all your notes over 32 MB, so nothing was saved. Shorten the text, then save.",
    fixInNotes: {
      note_secret_detected: {
        folder: "The kept note’s Category looks like a key or token, so nothing was saved. Bots read notes, so keep secrets out. Change the Category in Notes, then Find links again.",
        title: "The kept note’s Title looks like a key or token, so nothing was saved. Bots read notes, so keep secrets out. Change the Title in Notes, then Find links again.",
        tags: "A tag on the kept note looks like a key or token, so nothing was saved. Bots read notes, so keep secrets out. Remove the tag in the note’s file, then Find links again.",
      },
      note_invalid: {
        folder: "The kept note’s Category can’t be used, so nothing was saved. Keep to 8 levels and 64 characters each, with no empty level and no leading dot, “:”, “\\” or hidden characters. Change the Category in Notes, then Find links again.",
        title: "The kept note needs a Title of up to 200 characters, with no hidden characters, so nothing was saved. Change the Title in Notes, then Find links again.",
        tags: "A tag on the kept note isn’t allowed, so nothing was saved. Fix the tag in the note’s file, then Find links again.",
      },
    } as Record<string, Record<string, string>>,
    delete: "Delete note",
    saveDelete: "Save and delete",
    tags: (tags: string[]) => `Tags: ${tags.join(", ")}`,
    seen: (all: Readers) => `Who sees it: ${all.length ? readers(all) : "no bot"}`,
    moreGone: "The top of its file has other lines too. They go with it; Undo brings them back.",
    moreKept: "Saving removes the other lines at the top of this file. Undo brings them back.",
    empty: "This note has no text.",
    now: "Kept note, as it is now",
    newText: (title: string) => `New text for “${title}”`,
    whoLabel: "Who sees it",
    notShared: "Not shared",
    asNow: "As it is now",
    save: "Save…",
    copy: "Copy text",
    copied: "Copied",
    close: "Close",
    unsaved: (title?: string) => `${title ? `“${title}”` : "A note"} has unsaved changes in Notes, so nothing was changed. Open it there, click Edit, then Save, then Find links again. If Notes shows an older draft, copy what you need, then click Discard draft.`,
    bothKept: "Another program saved a note just now. Both versions are in Notes. Nothing was deleted.",
    accessUnsafe: "Thoth can’t read the file of who sees what. Nothing was changed.",
    failed: "That didn’t work. Nothing was changed. Try again.",
    waiting: (count: number) =>
      count === 1 ? "A note file from an earlier change is still set aside. Thoth tries to bring it back, as “Not shared”, the next time it starts."
        : `${count} note files from earlier changes are still set aside. Thoth tries to bring them back, as “Not shared”, the next time it starts.`,
    cantUndo: {
      noteEdited: "Can’t undo: the kept note, or who sees it, changed since then. Nothing was changed.",
      back: "Can’t undo: the deleted note is there already. Nothing was changed.",
      title: "Can’t undo: another note has the deleted note’s title now. Nothing was changed.",
      links_both_kept: "Can’t undo: another program saved a note just now. Both versions are in Notes.",
    } as Record<string, string>,
    /** the step stays: Undo goes on from where it stopped */
    undoFailed: (kind: string) =>
      kind === "links_unsaved" ? "Couldn’t undo: a note has unsaved changes in Notes. Going to Notes ends this Undo."
        : "Couldn’t finish Undo. Press Undo to try again.",
  },
};
