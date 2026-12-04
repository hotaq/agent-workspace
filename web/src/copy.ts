// Every word the app's own screen says, in one place (Engineering Lead, S9): buttons, labels, group headings,
// placeholders, hints, statuses, error copy and aria-labels. English (owner, S9; table by UX/UI:
// Shared/Transfers/s9-system/copy-en.md). Chat text and chat titles are the owner's own, as typed, and never come
// from here. Code and tests only ever read the screen's words from here.

/** Seconds, and from 60 s minutes and seconds, as the waiting lines show them: "5s", "1m 5s" */
const elapsed = (ms: number) => {
  const s = Math.max(0, Math.floor(ms / 1000));
  return s < 60 ? `${s}s` : `${Math.floor(s / 60)}m ${s % 60}s`;
};

export const T = {
  app: "Thoth", /* the name shown (owner, 2026-12-05); the repo, folders and identifier stay agent-workspace */
  /** Header status after "Codex · " */
  status: { starting: "Starting", start_error: "Couldn’t start", ready: "Ready", working: "Working", stopping: "Stopping" },
  /** Said by the screen reader after the status, when a message was queued */
  queuedSaid: "Queued",

  // the empty chat and starting (S5)
  startingTitle: "Starting Codex…",
  openingChat: (title: string) => `Opening “${title}”…`,
  emptyTitle: "Ask Codex anything",
  emptyTextOnly: "Codex replies with text only. It can’t run commands or edit files on this Mac.",
  emptySaved: "Chats are saved on this Mac, so you can pick up where you left off. · The first reply may take a little longer.",
  waiting: (ms: number) => `Waiting for reply · ${elapsed(ms)}`,
  starting: (ms: number) => `You can type once Codex starts · ${elapsed(ms)}`,
  restarting: (ms: number) => `Restarting Codex · ${elapsed(ms)}`,

  // turns
  you: "You: ",
  youSteered: "You added: ",
  steerLabel: "Added during reply",
  stopped: "Stopped",
  stoppedKept: "Stopped. The partial reply is kept.",
  notSaved: "Reply not saved because this turn stopped before it finished.",
  restarted: "Codex restarted. It still remembers this chat, except the reply that was in progress.",
  jump: "↓ Latest reply",
  /** What a copy icon says for 1.5 s after a press (tip and screen reader) */
  copy: { done: "Copied", failed: "Couldn’t copy" },
  /** The ⋯ under a reply and its menu (owner, S9: ⋯ only instead of the "Copy" text button; more items later) */
  reply: {
    group: "Reply actions",
    more: "More",
    menu: "Reply options",
    copyText: "Copy text",
    copyMarkdown: "Copy as Markdown",
  },
  codeCopy: "Copy code",

  // the box (S4, S7)
  boxLabel: "Message Codex",
  placeholder: {
    stopping: "Waiting to stop…",
    opening: "Opening chat…",
    starting: "Starting Codex…",
    openFailed: "You can send once the chat opens",
    startFailed: "You can send once Codex starts",
    working: "Ask Codex · Enter to add",
    ready: "Ask Codex",
  },
  send: "Send (Enter)",
  sendTitle: "Send (Enter) · Shift+Enter for new line",
  stop: "Stop (Esc)",
  stopping: "Stopping…",
  steer: "Add to current reply (Enter)",
  steerTitle: "Add to current reply (Enter) · Tab to queue",
  hint: {
    tooLong: "Message is too long. Try shortening it.",
    busy: "Codex is still replying. You can send when it’s done.",
    /** "Enter … · [Tab] …": the key between the two parts is drawn as a key */
    steer: ["Enter adds to this reply · ", "Tab", " queues it for later"],
    /** the first part shows, the second is for screen readers only on a narrow window (app.css) */
    working: ["Esc to stop", " · Enter to add · Tab to queue"],
    ready: ["Enter to send", " · Shift+Enter for new line"],
    stopping: "Stopping… You can send when it’s done.",
    stoppingLong: (ms: number) => `Still waiting for Codex to stop · ${elapsed(ms)} · Your message is kept`,
  },
  notice: { queue_back: "Your queued message is back in the box.", steer_back: "Couldn’t add it to the reply. Your message is back in the box." },
  queue: {
    group: "Queued message",
    edit: (text: string) => `Edit queued message: ${text}`,
    editTitle: "Click to edit",
    label: "Queued · ",
    drop: "Remove queued message",
  },

  // errors (S2, S8)
  error: {
    retryStart: "Try again",
    restart: "Restart Codex",
    resend: "Send again",
    retry: "Try again",
    not_installed: { title: "Codex isn’t installed", body: "This app works through the Codex CLI. Install Codex, then click Try again." },
    not_signed_in: { title: "Codex isn’t signed in", body: "Run this once in Terminal, then click Try again." },
    wrong_version: { title: "This Codex version isn’t supported", body: "Update the app or switch to a supported Codex version, then click Try again." },
    process_died: { title: "Codex quit before finishing", body: "Your message is back in the box. Send it again: Codex will restart and still remember this chat, except the unfinished reply." },
    unsafe_folder: { title: "The chat folder must be empty", body: "Move the files in this folder somewhere else, then click Try again." },
    timeout: { title: "Codex didn’t reply within 2 minutes", body: "This turn was canceled. You can keep chatting." },
    turn_failed: { title: "Codex couldn’t finish this reply", body: "Try sending again. If it still fails, you may have hit your Codex usage limit." },
    text_too_long: { title: "Message too long", body: "Messages can be up to 64 KB. Shorten it and send again." },
    other: { title: "Something went wrong talking to Codex", body: "Try restarting Codex. Everything on screen is kept." },
    openTitle: "Couldn’t open this chat",
    openAgain: "The chat is still on this Mac. Click Try again.",
    missing: "This chat’s file is no longer on this Mac.",
    notOurs: "This chat wasn’t made by this app.",
    unsafe: "Codex refused this app’s safe settings for this chat.",
  },

  // the chat list (S8)
  list: {
    nav: "Saved chats",
    toggle: "Show sidebar",
    toggleTitle: "Show sidebar (⌘\\)",
    marksBoth: " · Some chats finished and some failed",
    marksError: " · A chat failed",
    marksDone: " · A chat finished",
    hide: "Hide sidebar",
    hideTitle: "Hide sidebar (⌘\\)",
    loading: "Loading chats…",
    failed: "Couldn’t load chats",
    empty: "No saved chats yet. A chat shows up here after its first message.",
    more: "Show older chats",
    /** a saved chat with no title */
    untitled: "Untitled chat",
    newChat: "New chat",
    newChatTitle: "New chat (⌘N)",
    newChatKeys: "⌘N",
    working: "Working",
    stopping: "Stopping",
    done: "Done",
    error: "Failed",
    group: { today: "Today", yesterday: "Yesterday", earlier: "Earlier" },
  },

  // search (S9)
  search: {
    open: "Search chats",
    openTitle: "Search chats (⌘F)",
    placeholder: "Search chats",
    field: "Search chats by name",
    close: "Close search",
    loading: "Searching older chats…",
    failed: "Couldn’t search older chats. Showing loaded chats only.",
    noMatch: (q: string) => `No chats match “${q.trim()}”`,
    found: (n: number) => (n === 1 ? "1 chat found" : `${n} chats found`),
  },
} as const;

export type GroupKey = keyof typeof T.list.group;
