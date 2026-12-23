// The words of the Notes page (S18 L3). Apart from strings.ts so that the main bundle does not carry them: only the
// Notes chunk imports this file. The Notes button's own label stays in `T.notes.page`.
import { T } from "./strings.ts";

export const N = {
  page: T.notes.page,
  close: "Close Notes",
  back: "All notes",
  search: "Search notes",
  newNote: "New note",
  count: (n: number) => `${n} note${n === 1 ? "" : "s"} · Markdown`,
  noMatch: (q: string) => `No note has “${q}” in its title or text.`,
  whoSees: (folder: string) => `Who sees ${folder}`,
  followsFolder: "Follows its category",
  notShared: "Not shared",
  editing: "editing",
  edit: "Edit",
  whoSeesIt: "Who sees it",
  more: "More for this note",
  delete: "Delete note",
  unshare: "Stop sharing with bots",
  folderField: "Category",
  unsorted: "No category",
  defaultFolder: "Notes",
  whoFolder: (folder: string, bots: string) => `${folder}’s bots: ${bots}.`,
  accessUnsafe: "The file that says who sees what can’t be read, so no bot sees any note. Nothing was changed.",
  truncated: "Some notes aren’t listed: the Notes folder holds more than this page reads, or a folder is nested more than 8 levels deep.",
  openAsk: (url: string) => `Open ${url} in your browser?`,
  open: "Open",
  deleted: (title: string) => `“${title}” deleted.`,
  undo: "Undo",
  seenBy: "Seen by",
  notSeen: (names: string) => `Not ${names}`,
  level: { always: "always", relevant: "when relevant", never: "never" },
  unshared: {
    title: "No bot sees this note yet.",
    body: "A new note stays hidden from every bot until you choose, even in a category bots can see.",
    choose: "Choose who sees it",
  },
  linkedFrom: (n: number) => `Linked from ${n} note${n === 1 ? "" : "s"}`,
  mentions: "Not linked yet, but mentions this title",
  missing: "Not written yet",
  create: "Create",
  unsafeLink: "Link can’t open: it runs code",
  blockedImage: (src: string) => `Image from the web not loaded (${src}). Notes show only images saved with them.`,
  // editor
  titleField: "Title",
  textField: "Note text",
  hint: (size: string) => `${size} · Markdown · [[ links a note`,
  cancel: "Cancel",
  /** Closes a banner that only says what happened */
  dismiss: "Dismiss",
  /** #183 I5: the shelf holds `n` drafts, the most; the editor stays open until this draft is saved or discarded */
  shelfFull: (n: number) => `You have ${n} notes with unsaved changes, the most Thoth can keep. Save this one, or discard its changes, to leave.`,
  discardChanges: "Discard changes",
  save: "Save",
  saving: "Saving…",
  tryAgain: "Try again",
  pickLabel: "Link to a note",
  pickNew: (q: string) => `New note “${q}”`,
  pickKeys: "↑↓ to choose · Enter links · Esc closes",
  /** A refused note, by the field that has to change. Never repeats what was typed */
  fieldError: {
    note_secret_detected: {
      folder: "The Category looks like a key or token, so the note wasn’t saved. Bots read notes, so keep secrets out. Change the Category to save.",
      title: "The Title looks like a key or token, so the note wasn’t saved. Bots read notes, so keep secrets out. Change the Title to save.",
      tags: "A tag on this note looks like a key or token. Tags can’t be edited here: copy your text, remove the tag in the note’s file, then reopen the note.",
      text: "Something in the Note text looks like a key or token, so the note wasn’t saved. Bots read notes, so keep secrets out. Remove that line to save.",
    },
    note_invalid: {
      folder: "This Category can’t be used. Keep to 8 levels and 64 characters each, with no empty level and no leading dot, “:”, “\\” or hidden characters.",
      title: "A note needs a Title of up to 200 characters, with no hidden characters. Change the Title to save.",
      tags: "A tag on this note isn’t allowed. Tags can’t be edited here: copy your text, fix the tag in the note’s file, then reopen the note.",
      text: "The Note text has a hidden control character. Remove it to save.",
    },
  } as Record<string, Record<string, string>>,
  /** A note made for the owner that was not made: it has no box to mark, so the banner says it. A refused [[link]] names the
   *  field and never repeats what was typed; Undo of a delete checks no text, so it fails only on the disk */
  notMade: {
    restored: "The note wasn’t restored. Try Undo again before you open anything else.",
    linked: "The linked note wasn’t created",
  },
  notMadeWhy: {
    note_secret_detected: {
      folder: "its Category looks like a key or token",
      title: "its Title looks like a key or token",
    },
    note_invalid: {
      folder: "its Category can’t be used",
      title: "its Title isn’t allowed",
    },
  } as Record<string, Record<string, string>>,
  /** A linked note takes the Category of the note it was made from, so a refused one is that note's, not the new one's */
  linkedFolderWhy: {
    note_secret_detected: "it uses this note’s Category, which looks like a key or token",
    note_invalid: "it uses this note’s Category, which can’t be used",
  } as Record<string, string>,
  /** invoke error kinds (Dev 2, note_* commands): a field's words show under it; the rest in a banner that keeps the text */
  error: {
    note_secret_detected: "This looks like a key or token, so the note wasn’t saved. Bots read notes, so keep secrets out.",
    note_too_big: "A note is at most 128 KB. Split it into two notes to save.",
    note_duplicate_title: "Another note already has this title. Pick a different title to save.",
    note_invalid: "Something in this note isn’t allowed, so it wasn’t saved.",
    note_conflict: "This note changed somewhere else since you opened it. Copy your text, then reopen the note.",
    note_not_found: "This note was deleted somewhere else. Copy your text to keep it.",
    note_unreadable: "Thoth can’t use this note’s file. It’s still on disk, but there may be two copies of it, or it may be over 128 KB or damaged. Fix it in the Notes folder, then try again.",
    note_io: "The Notes folder can’t be written right now.",
    note_unsafe: "The Notes folder can’t be written right now.",
    note_truncated: "The Notes folder is too big, or a folder in it is nested more than 8 levels deep, so notes can’t be saved and some can’t be opened. Their files are still on disk. Remove some notes or flatten the folders, then try again.",
    note_indexing: "Your notes are still being read. Try again in a moment.",
    access_unsafe: "Who sees what couldn’t be saved.",
  } as Record<string, string>,
  couldntSave: "Couldn’t save.",
  kept: "Your text is still here; nothing was lost.",
  /** #183 I4: Edit found a draft left on the shelf for an older version of the note (its rev changed somewhere else).
   *  A banner over the editor, which holds the new version; the draft stays until Discard (docs/design/S18-notes-stale-draft) */
  stale: {
    title: "Your unsaved draft is older than this note.",
    body: "The note changed somewhere else after you left it, so you’re editing the new version. Copy your draft to keep what you wrote.",
    copy: "Copy draft",
    discard: "Discard draft",
    copied: "Draft copied. Paste it here, or anywhere you keep it.",
    copyFailed: "Couldn’t copy the draft. It stays here until you discard it.",
  },
  // who sees a category
  category: "Category",
  folderLead: (n: number, size: string) => `${n} note${n === 1 ? "" : "s"} · ${size}. Shared notes in this category follow these settings. A new note stays hidden from every bot until you share it.`,
  colBot: "Bot",
  colSees: "Sees",
  colSent: "Sent each chat",
  levels: { always: "Always", relevant: "When relevant", never: "Never" },
  levelLabel: (bot: string) => `What ${bot} sees`,
  titlesPreview: "titles + preview",
  levelsHelp: "Always: the notes go into every new chat. When relevant: the bot gets each title and a short preview, and opens a note when it needs the rest. Never: the bot can’t open it, even by name.",
  /** Security I5 (Lead's words): what a note sent to a chat leaves behind, and how to remove it (thread/delete
   *  removes the copy, archive keeps it) */
  copyKept: "Changes apply to new chats only. A note already sent to a chat stays in that chat's history on this Mac until you delete the chat (archiving keeps it).",
  /** opening a note was refused for the folder: nothing was being written */
  openFailed: "This note can’t be read right now.",
  /** rows are listed, but something could not be seen */
  someUnread: "Some notes can’t be read right now.",
  /** I85: notes reached only through a link are never read, so their absence is said */
  linked: "Some notes aren’t shown. Their files are links to other files, and Thoth doesn’t open those.",
  // empty and load error
  emptyTitle: "No notes yet",
  emptyBody: "Write down what your bots should know: how you like answers, project facts, checklists. Link notes with [[ ]]. A new note is hidden from every bot until you choose who sees it.",
  loadFailed: "Couldn’t open your notes",
  loadFailedBody: "The Notes folder can’t be read right now. Nothing was changed.",
  // B8: a note the model asks to write (shown, not wired until L2)
  suggest: {
    title: (engine: string) => `${engine} suggests a note`,
    meta: (folder: string, size: string) => `New note in ${folder} · ${size} · not saved yet. After you accept, no bot sees it until you choose who does.`,
    own: "Bots can’t save notes on their own",
    dismiss: "Dismiss",
    edit: "Edit first",
    accept: "Accept",
  },
};
