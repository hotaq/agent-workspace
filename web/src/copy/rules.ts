// The words of a bot's rules (S36, docs/stories/S36-bot-rules.md): the chat line, the cards and the Rules section.
// They follow the pictures the owner approved on 2026-12-28; `bot` is the bot's name, shown as plain text.

const over = (n: number) => `${n} ${n === 1 ? "character" : "characters"} too long.`;

export const R = {
  /** the name of the field a rule is typed in */
  field: "Rule",
  add: "Add rule",
  cancel: "Cancel",
  undo: "Undo",

  chat: {
    ask: "Make this a rule?",
    askNote: (bot: string) => `${bot} will follow it in every new chat.`,
    dontAdd: "Don’t add",
    edit: "Edit",
    tooLong: (n: number) => `${over(n)} Make it shorter to add it.`,
    swap: "Replace the old rule?",
    swapNote: "Replace deletes the old rule. Your choice applies to every new chat.",
    /** Its own line before the buttons, when the chat has read other text or Thoth can't tell. "may": it is never sure */
    outside: "This rule may come from something this chat read, like a file, web page or note. Add it only if you asked for it.",
    /** The same on a replace: Keep both and Replace both save the new rule */
    outsideSwap: "The new rule may come from something this chat read, like a file, web page or note. Save it only if you asked for it.",
    old: "Old",
    new: "New",
    keepOld: "Keep old",
    keepBoth: "Keep both",
    replace: "Replace",
    /** What a line says before the rule's own text */
    done: {
      added: "Rule added",
      replaced: "Rule replaced",
      removed: "Rule removed",
      notAdded: "Not a rule",
      already: "Already a rule",
      back: "Old rule is back",
      kept: "Old rule kept",
    },
    removedNote: "New chats won’t follow it.",
    openRules: "Open rules",
    /** Why nothing was saved; never the refused text */
    problem: {
      tooLong: () => "Rule not added. It’s longer than 200 characters.",
      full: (bot: string) => `Rule not added. ${bot} already has 20 rules.`,
      unreadable: (bot: string) => `Rule not added. Thoth can’t read ${bot}’s rules.`,
      secret: () => "Rule not added. It looks like a password or key.",
      hidden: () => "Rule not added. It has hidden characters.",
      stale: () => "Rule not replaced. The old rule was changed or deleted, so nothing was saved.",
      notUndone: () => "Not undone. This rule was changed or deleted.",
      startedWithout: (bot: string) => `This chat started without ${bot}’s rules. Thoth can’t read them.`,
      // the pictures have no case for a save or an Undo that just fails (disk, store)
      failed: () => "Nothing was saved. Try again.",
      notUndoneYet: () => "Not undone. Try again.",
    },
  },

  settings: {
    title: "Rules",
    why: (bot: string) => `What ${bot} must do in every chat. What it only needs to know goes in Memory.`,
    when: "New chats start with these. Chats already started may keep the old ones.",
    none: "No rules yet. Add one here, or say “from now on…” in a chat.",
    delete: "Delete",
    save: "Save",
    deleted: "Rule deleted",
    full: "20 of 20 rules. Delete one to add another.",
    tooLong: (n: number) => `${over(n)} Make it shorter to save it.`,
    /** Why a save was refused; never the refused text */
    refused: {
      secret: "Rule not saved. It looks like a password or key.",
      hidden: "Rule not saved. It has hidden characters.",
    },
    unreadable: (bot: string) => `Thoth can’t read ${bot}’s rules. New chats start without them until this is fixed.`,
    tryAgain: "Try again",
    /** under `unreadable`, when the refused file is rules.json (owner's choice A, 2026-12-29) */
    stuck: "Still not working? Move rules.json to your Desktop and try again. All bots then have no rules. The file keeps the old ones.",
    show: "Show in Finder",
    // not in the approved pictures: proposed words, for UX/UI and the owner
    noFinder: "Finder didn’t open. Click Show in Finder again.",
    defaultLead: "Default is the bot Thoth starts with. You can change its rules and its place in the list.",
  },
};
