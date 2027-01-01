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
  starting: (ms: number) => `You can type now · it sends when Codex starts · ${elapsed(ms)}`,
  restarting: (ms: number) => `Restarting Codex · ${elapsed(ms)}`,

  // turns
  you: "You: ",
  youSteered: "You added: ",
  steerLabel: "Added during reply",
  compacting: "Compacting the context…", // S19 spec 4 (S19-slash-menu): the pending line from Enter on /compact until Codex answers
  compacted: "Context compacted", // S19: the line between the messages before and after the chat was compacted (both engines, auto compaction too; no numbers: S25)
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
    /** S24: a chat that can only queue (Claude): no Enter-to-add */
    queue: ["", "Tab", " queues it for later"],
    workingQueue: ["Esc to stop", " · Tab to queue"],
    ready: ["Enter to send", " · Shift+Enter for new line"],
    stopping: "Stopping… You can send when it’s done.",
    stoppingLong: (ms: number) => `Still waiting for Codex to stop · ${elapsed(ms)} · Your message is kept`,
  },
  notice: {
    queue_back: "Your queued message is back in the box.",
    // a Claude turn found the sign-in revoked while the app still said Ready (copy: UX/UI, 2026-12-14; role=alert)
    claude_signed_out: "You’re signed out of Claude. Your message is back in the box. Sign in, then send it again.",
    steer_back: "Couldn’t add it to the reply. Your message is back in the box.",
    steer_folder: "Not added: this chat’s folder can’t be used. Your message is back in the box.", // S35: a folder refusal
    // S19: the box's `/compact` (copy: UX/UI, S19-slash-menu)
    // S25 (copy: UX/UI, S25-claude-compact-copy): `/compact` works in Claude chats, except folder chats (R7)
    compact_claude: "/compact isn’t available in folder chats yet. Nothing was sent.", // Enter in a folder chat
    slash_claude: "Only /compact works in Claude chats. Nothing was sent.", // any other /word
    compact_busy: "Wait until this reply finishes, then press Enter again. Nothing was sent.", // both engines
    compact_empty: "Nothing to compact yet. Send a message first.", // the CLI had no message to compact: retrying would fail again
    compact_args: "Type /compact on its own. Instructions after it aren’t supported yet. Nothing was sent.", // `/compact text`, or spaces before it (D1)
    compact_not_open: "This chat isn’t open yet. Nothing was sent.",
    compact_stopped: "Compacting was stopped. Your messages are unchanged.",
    compact_failed: "Couldn’t compact the context. Your messages are unchanged. Type /compact to try again.",
  },
  /** S19: the menu that opens when the box starts with "/" */
  slash: {
    label: "Commands",
    compact: "Summarize earlier messages to free up context",
    keys: "↑↓ to choose · Enter runs · Esc closes",
    keysOff: "Esc closes",
    busy: "Wait until this reply finishes", // both engines (S25)
    starting: "Wait until this chat is ready", // both engines (S25)
    claude: "Not available in folder chats yet", // the menu row of a folder chat (R7)
  },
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
    stillAnswering: "This chat is still answering. Try again when the reply ends.",
    stop: "Stop",
    missing: "This chat’s file is no longer on this Mac.",
    notOurs: "This chat wasn’t made by this app.",
    unsafe: "Codex refused this app’s safe settings for this chat.",
    unsafeClaude: "Claude refused this app’s safe settings for this chat.",
    /** S10: a saved folder chat whose folder no longer passes (moved, now a link, …): the folder first, then why (UX/UI) */
    folderRefused: (why: string, path: string) => `This chat’s work folder ${path} can’t be used now. ${why} Fix the folder, then click Try again.`,
    folderGoneTitle: "This chat’s folder can’t be used",
    folderGone: (why: string) => `Your message was not sent. ${why} Fix the folder, then send again.`,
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
    /** S10: listing the saved folder chats ran out of time or failed */
    foldersPartial: "Some folder chats couldn’t be listed.",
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

  manage: {
    more: (title: string) => `More for ${title}`,
    rename: "Rename",
    archive: "Archive",
    unarchive: "Unarchive",
    delete: "Delete",
    deleteMenu: "Delete…",
    cancel: "Cancel",
    name: "Chat name",
    renameHint: "Enter saves · Esc cancels",
    busy: "Stop the reply first",
    confirm: (title: string) => `Delete “${title}”?`,
    permanent: "Its messages are deleted for good.",
    archiveInstead: "To keep them, archive it instead.",
    /** S17: deleting a Claude folder chat does not touch the folder's files */
    keepFiles: (name: string) => `Files in ${name} stay as they are.`,
    archived: "Archived",
    empty: "No archived chats. Archive one from its ⋯ menu to keep it out of the list.",
    failed: "Couldn’t load all archived chats.",
    loading: "Loading archived chats…",
    badTitle: "Enter a name of up to 512 bytes on one line.",
    unavailable: "This chat is no longer available.",
    wait: "Codex didn’t answer.",
    /** S37: a Claude chat that could not be renamed, archived, unarchived or deleted: the whole line, it never names Codex */
    claudeAgain: (action: string) => `Couldn’t ${action} it. Try again.`,
    recordUpdate: "Codex changed the chat, but the app couldn’t save the folder record.",
    /** S18 L4: the chat is gone from the app, but a part of it was archived in Codex or in neither of Codex's lists, so it was left there */
    notListed: "Deleted here. A part of this chat may still be in Codex (archived there, or moved to another folder or account?).",
    couldNot: (action: string, why: string) => `Couldn’t ${action} it: ${why}`,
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
    /** S10: some folder chats couldn't be listed (the note above has Try again): not "No chats" outright (Tester T3) */
    noMatchShort: (q: string) => `No listed chats match “${q.trim()}”`,
    found: (n: number) => (n === 1 ? "1 chat found" : `${n} chats found`),
  },

  /** S10 PR 4: the chat's MCP servers (UX/UI, Shared/Transfers/s10-mcp-servers) */
  mcp: {
    chip: (n: number) => (n === 1 ? "1 MCP server" : `${n} MCP servers`),
    notConnected: (n: number) => `${n} not connected`,
    starting: (n: number) => `${n} starting`,
    list: "MCP servers",
    listLabel: "MCP servers in this chat",
    note: "Codex asks you before it uses a tool.",
    state: { connected: "Connected", signIn: "Needs sign-in", starting: "Starting…", failed: "Failed" },
    failedName: "MCP servers",
    failedSum: "couldn’t check",
    failedTitle: "Codex didn’t list its MCP servers",
  },

  /** S14: the model and thinking picker in the text box (docs/design/S14-model-picker/spec.md) */
  model: {
    menu: "Model and thinking",
    label: "Model · from the next message",
    thinking: "Thinking",
    /** The button's title and aria-label: the full text, even when the screen shows less */
    button: (model: string, effort: string | null) => (effort === null ? `Model: ${model}. Change model` : `Model: ${model}, thinking: ${effort}. Change model`),
    /** Only what the thread runs on is known: it can't be changed now */
    keeps: (model: string, effort: string | null) => `${effort === null ? `Model: ${model}` : `Model: ${model}, thinking: ${effort}`}. Couldn’t load the models, so this chat keeps them.`,
    loading: (model: string, effort: string | null) => `${effort === null ? `Model: ${model}` : `Model: ${model}, thinking: ${effort}`}. Loading the models.`,
    // S16: the provider column (owner's pick C v2, docs/design/S16-engine-switch/DECISION.md)
    providers: "Provider",
    /** A provider's name on its icon (tip and aria-label); a dot on the icon says it isn't set up */
    needs: (provider: string) => `${provider} · not set up yet`,
    /** In place of the Codex models while they can't be listed */
    noList: { loading: "Loading the models…", failed: "Couldn’t load the models" },
    /** One line under the list: why this chat can't move to a provider */
    lock: {
      started: (provider: string) => `To use ${provider}, start a new chat.`,
      history: (provider: string) => `${provider} can’t join this chat: it has no record of which notes it was sent (it may be from before an update). Start a new chat to use ${provider}.`,
      /** I73: a note it was sent is not in the note list, so there is no permission the owner could give */
      unlisted: (provider: string) => `${provider} can’t join this chat: a note it used isn’t listed, so Thoth can’t check who may see it. Start a new chat to use ${provider}, or fix the Notes folder first.`,
      /** S18 L4: a chat that works in a folder keeps its engine */
      folder: "This chat works in a folder, so it stays on Codex. Folder chats can’t switch.",
      /** S18 L4 (B11): a note it was sent that only Codex may see; the note's name sits between the two parts, in bold */
      note: (provider: string) => [`${provider} can’t join this chat: it used the note `, `, which only Codex may see. Allow it for ${provider} in Notes, or start a new chat.`] as const,
    },
    /** S23 (UX/UI copy): the one line on each Claude level, as Codex's own lines show on its levels (the title of each stop) */
    effortHint: {
      low: "Quickest answers, least thinking",
      medium: "Balanced speed and depth",
      high: "Thinks harder, for most work",
      xhigh: "Thinks longer, for long, hard tasks",
      max: "Thinks the most. Slowest, and uses the most of your Claude limits",
    } as Record<string, string>,
    /** S23: under the locked model rows of a Claude chat that has started (its Thinking level can still change) */
    stays: (model: string) => `This chat stays on ${model}. Start a new chat to use another.`,
    /** S37: under the models of a started Claude chat while its reply runs */
    afterReply: "Claude is still answering. A new model starts after this reply.",
    /** S37: on the row of a model new chats can't take; only a chat that is on it shows the row */
    older: "Older model. Once you switch, you can’t go back.",
    /** S37: one small line on a Claude model's row */
    note: { "claude-fable-5-2": "May cost extra on some Claude plans" } as Record<string, string>,
    /** S18 L4: under Claude's models, in a chat that already has talk in it (look A: one tap, no confirm step) */
    switchNow: "This chat moves to Claude from your next message. Claude gets a summary of the talk above and sees the same notes.",
    switchWait: "Codex is still answering. Claude takes over when the reply ends.",
  },
  /** S18 L4: the line where the chat changed engine, and what the chat could not do */
  switched: {
    divider: (provider: string) => `Now on ${provider} · it got a summary of the talk above`,
    show: "Show what it got",
    hide: "Hide what it got",
    got: "What Claude got",
    gotSize: (bytes: number) => (bytes < 1024 ? `${bytes} B` : `${(bytes / 1024).toFixed(1)} KB`),
    gotFailed: "Couldn’t read what Claude got.",
    failed: "Couldn’t move this chat to Claude. It stays on Codex.",
    note: (note: string) => `Claude can’t join this chat: it used the note “${note}”, which only Codex may see.`,
    busy: "Codex is still answering. Try again when the reply ends.",
    limit: "This chat has moved engines too many times. Start a new chat.",
  },

  // S10: the work folder (UX/UI mock A, Shared/Transfers/s10-work-folder/, owner pick 2026-12-05)
  folder: {
    chip: (path: string | null) => `Work folder: ${path ?? "none"}`,
    none: "No folder",
    menu: "Work folder",
    menuLabel: (provider: string) => `${provider} works in`,
    lastUsed: "last used",
    choose: "Choose folder…",
    noneNote: "Text only: no files, no commands",
    /** `place`: a project folder's short name, or the path of a bot's own folder (S35) */
    emptyFolder: (place: string) => `Codex edits files and runs commands in ${place}, and can read other files on this Mac, without asking. It asks before it changes a file outside the folder. Commands have no network.`,
    /** S17, S21 copy A: what Claude does in a folder chat (commands on in every build since the S21 flip) */
    emptyFolderClaude: (name: string) => `Claude reads and edits files and runs commands in ${name} without asking. Commands can change or delete files there and have no network. Claude asks first before it changes files that other tools run, like AGENTS.md, and can’t use files outside the folder.`,
    /** S35: the bot's own folder, and Default before its first message */
    own: {
      note: "this bot’s own",
      memory: "Memory for this folder…",
      chip: "Own folder",
      title: "Work folder: Default’s own, in ~/Thoth/Bots",
      sub: "In ~/Thoth/Bots. Made when you send the first message.",
      place: "Default’s own folder in ~/Thoth/Bots",
      mcp: "It can also use the MCP servers from your Codex setup, and asks you before it uses a tool.",
      mcpClaude: "It can also use the MCP servers added in Thoth’s Settings, and asks you before it uses a tool.",
      later: "The folder is made when you send the first message.",
      /** The line when the bot's own folder could not be made or used; `why`: one of the sentences below */
      skipped: (bot: string, why: string) => `Couldn’t use ${bot}’s folder, so this chat has no folder. ${why}`,
      why: {
        parent: "~/Thoth/Bots must be a normal folder you own, not a link or a file.",
        replaced: (path: string) => `${path} is now a link or a file.`,
        make: "Thoth couldn’t make it in ~/Thoth/Bots.",
        inUse: (other: string) => `${other} chats already use it. To work with files here, choose another folder.`,
        record: "Thoth couldn’t read its list of bot folders.",
      },
    },
    /** S17: one provider holds a folder (`other`: the one that has chats in it) */
    inUse: (other: string) => `${other} chats already use this folder. Choose another folder, or delete those chats first.`,
    refused: (name: string, path: string, why: string) => `${name} (${path}). ${why}`,
    /** Ends a refusal when the chat has a folder: the chip stays on it */
    still: (name: string) => `This chat still uses ${name}.`,
    stays: (name: string) => `This chat stays with ${name}.`,
    /** Why a folder was refused (Rust `FolderRefusal::code`) */
    why: {
      cannot_check: "This folder couldn’t be checked.",
      missing: "This folder can’t be found.",
      not_directory: "Choose a folder.",
      symlink: "Symbolic links can’t be used as a work folder.",
      not_owned: "Choose a folder you own.",
      root_or_home: "Your home folder and folders above it can’t be used.",
      hidden_home: "Hidden folders in your home folder can’t be used.",
      home_system: "Library and Applications in your home folder can’t be used.",
      app_data: "The app’s data folders, their parents and their subfolders can’t be used.",
      temporary: "System temporary folders can’t be used.",
      system: "System folders can’t be used.",
      private_name: "Codex can’t start here: a private folder in your home folder has a name Thoth can’t protect.",
      pattern_name: "Codex can’t work in a folder whose path has [ ] * ? { } or \\. Rename it, or choose another folder.",
      other: "Codex couldn’t start in this folder.",
      otherClaude: "Claude couldn’t start in this folder.",
      case_sensitive: "This disk treats capital and small letters as different names, so Claude can’t work here. Choose a folder on the Mac’s main disk.",
    },
  },
  /** One quiet line per step of a folder chat's turn */
  /** S29 (A2): the one line under a reply that folds its steps: while it works "Working… · Running npm test · 9s", after "5 steps · 12s" (no time for a saved chat) */
  fold: {
    working: (now: string, ms: number) => ["Working…", now, elapsed(ms)].filter((x) => x !== "").join(" · "),
    done: (n: number, ms: number | null) => [n === 1 ? "1 step" : `${n} steps`, ...(ms === null ? [] : [elapsed(ms)])].join(" · "),
  },
  step: {
    running: "Running",
    ran: "Ran",
    /** a command that never finished (no exit code): its turn stopped or failed */
    stopped: "Stopped",
    unfinished: "didn’t finish",
    blocked: "Blocked",
    edited: "Edited",
    searching: "Searching",
    searched: "Searched",
    opening: "Opening",
    opened: "Opened",
    foundIn: "Searched a page for",
    exit: (code: number) => `exit ${code}`,
    files: (n: number) => (n === 1 ? "1 file" : `${n} files`),
    pages: (n: number) => (n === 1 ? "1 page" : `${n} pages`),
    tool: { running: "running", done: "done", failed: "failed", declined: "declined" },
    showAll: (n: number) => `Show all ${n} lines`,
    showLess: "Show last lines",
    noOutput: "No output",
    /** S10 PR 4: why rule 3 refused a file Codex asked to use, with no card (Rust `Guard::check_path` codes) */
    blockedWhy: {
      not_plain: "Codex asked for a path that isn’t a plain full path.",
      link: "A symbolic link is on its path.",
      symlink: "A symbolic link is on its path.",
      no_folder: "Its folder doesn’t exist.",
      not_file: "Only files can be allowed, not folders.",
      protected: "It’s a protected file: .git, .env, keys and the app’s data are never allowed.",
      not_owned: "Its folder isn’t yours, so Codex can’t be allowed there.",
      root_or_home: "Files right in your home folder or above it can’t be allowed.",
      hidden_home: "It’s in a hidden folder in your home folder.",
      home_system: "It’s in Library or Applications in your home folder.",
      app_data: "It’s in the app’s data folders.",
      temporary: "It’s in a system temporary folder.",
      system: "It’s in a system folder.",
      other: "This file can’t be allowed.",
      command: "This command wasn’t run. Commands run only in this chat’s folder, with no network.",
      /** S21: the turn's 30 minutes for commands are spent */
      command_time: "This command wasn’t run. This turn has used its 30 minutes for commands. Send a new message to run more.",
      command_disk: "This command wasn’t run. The Mac has less than 2 GB of free disk space.",
      command_failed: "This command wasn’t run. Thoth couldn’t start it safely.",
    } as Record<string, string>,
    /** A saved chat's older step whose output or diffs were not kept */
    notKept: "Not kept for older steps",
    /** The line a card leaves behind */
    log: {
      once: "You allowed once",
      chat: "You allowed for this chat",
      declined: "You declined",
      reply: "You declined with a reply",
      timeout: "Declined: no answer in 5 minutes",
      stopped: "Declined: you stopped",
      ended: "Not needed: Codex went on",
      released: "Declined: the chat closed",
      quit: "Declined: the app closed",
      /** You answered; Rust has not said yet what came of it */
      pending: "Sending your answer…",
      /** You allowed, but Rust checked the files again and some (partial) or all (recheck) no longer passed */
      partial: "Allowed some: others changed",
      recheck: "Not allowed: files changed",
    },
  },
  /** The Allow / Decline card */
  ask: {
    readFile: (folder: string) => `Read a file outside ${folder}`,
    writeFile: (folder: string) => `Write a file outside ${folder}`,
    readFileIn: (folder: string) => `Read a file in ${folder}`,
    writeFileIn: (folder: string) => `Write a file in ${folder}`,
    cut: (lines: number, size: string, by = "Claude will write") => `… ${lines} more line${lines === 1 ? "" : "s"} (${size}) not shown. ${by} this part too. Decline if you need to see it first.`,
    /** Characters the screen would not show (controls, bidi, zero-width, tag characters) are shown as ⟨U+XXXX⟩ */
    hidden: (n: number) => `This text has ${n} hidden character${n === 1 ? "" : "s"}, shown as ⟨U+…⟩.`,
    cutBytes: (size: string, by = "Claude will write") => `… ${size} more not shown. ${by} this part too. Decline if you need to see it first.`,
    /** Direction A (approval-card-compact): "Edit AGENTS.md" then a muted "in s21-claude"; +N −M on the right */
    edit: "Edit",
    /** The full path (the title shows the path inside the folder), said by a screen reader */
    fullPath: (path: string) => `Full path: ${path}`,
    changes: "Changes",
    esc: "esc",
    in: (folder: string) => `in ${folder}`,
    stat: (add: number, del: number) => `${add} line${add === 1 ? "" : "s"} added, ${del} removed`,
    showMore: (n: number) => `Show ${n} more line${n === 1 ? "" : "s"}`,
    showLess: "Show fewer lines",
    everyPlace: "Replaces every place the old text appears.",
    empty: "Empty",
    /** The name in `noteAlways` when a card covers more than one file */
    someFile: "one of these files",
    noteAlways: {
      agents: (name: string) => `Asks every time: other agents read ${name} as instructions.`,
      runs: (name: string) => `Asks every time: other tools read or run ${name} on their own.`,
    },
    useFiles: (n: number, folder: string) => `Use ${n} files outside ${folder}`,
    /** Some or all of them are inside the folder */
    useSomeFiles: (n: number) => `Use ${n} files`,
    tool: "Use a tool on an MCP server",
    file: "File",
    read: "Read",
    write: "Write",
    server: "Server",
    toolName: "Tool",
    says: "Codex says: ",
    decline: "Decline",
    once: "Allow once",
    chat: "Allow for this chat",
    note: (scope: string) => `“For this chat” allows only ${scope}, until you close the chat.`,
    scope: { file: "this same file", files: "these same files", tool: "this same tool with these arguments" },
    more: (n: number) => `${n} more waiting`,
    status: "Needs you",
    placeholder: (provider: string) => `Reply to decline and tell ${provider} why`,
    sendDecline: "Decline and send",
  },
  /** The Memory page, one list (docs/design/memory-simple). The words about trust were agreed with Security: don't change one
   *  without asking */
  memoryPage: {
    title: "What your bots remember",
    add: "Add a memory",
    lead: "Tell a bot “remember that…” in any chat and it shows up here. Click a memory to change or delete it.",
    newChats: "New chats use your changes. Chats already open don’t.",
    loading: "Loading memories…",
    fileKept: (file: string) => `The file is ${file}. No memories were deleted.`,
    cantLoad: "Couldn’t load your memories.",
    cantLoadGroup: "Couldn’t load everything here.",
    cantReadFolders: "Some folder memories couldn’t be read.",
    hidden: (n: number) => n === 1
      ? "Memories for 1 folder are saved but not shown. The folder may have been moved or deleted."
      : `Memories for ${n} folders are saved but not shown. The folders may have been moved or deleted.`,
    cantOpenFolder: (folder: string) => `Couldn’t open the ${folder}.`,
    tryAgain: "Try again",
    empty: "Nothing yet. Tell any bot what to remember, in your own words, and it shows up here.",
    forExample: "For example",
    example: "Remember that I use pnpm, not npm.",
    nothingHere: "Nothing yet.",
    everyBot: (one: boolean) => `Every bot uses ${one ? "this" : "these"}`,
    onlyBot: (bot: string, one: boolean) => `Only ${bot} uses ${one ? "this" : "these"}`,
    anyBot: (folder: string, one: boolean) => `Any bot in the ${folder} uses ${one ? "this" : "these"}`,
    /** a folder's name on this page; `above` tells two of the same name apart. Never a path */
    folder: (name: string, above: string[]) => `${name} folder${above.map((a) => ` in ${a}`).join("")}`,
    almostFullOwn: "Almost full. Delete one you added to make room.",
    almostFullBot: "Almost full. Delete one a bot saved to make room.",
    notChecked: "Saved after reading a file or web page. Not checked yet.",
    check: "Check",
    readFirst: "Read first",
    field: "Memory",
    addLabel: "Remember that…",
    who: "Who uses it",
    forEvery: "For every bot",
    forBot: (bot: string) => `Only for ${bot}`,
    forFolder: (folder: string) => `For any bot in the ${folder}`,
    chooseWho: "Choose who uses it",
    botGone: "That bot was deleted. Choose who uses this.",
    folderGone: (folder: string) => `Couldn’t open the ${folder}. Choose who uses this.`,
    changeThis: "Change this memory",
    checkThis: "Check this memory",
    deleteThis: "Delete this memory",
    byYou: (date: string) => `Saved by you · ${date}`,
    bySaver: (engine: string, chat: string | null, date: string) => `Saved by ${engine}${chat ? ` in “${chat}”` : ""} · ${date}`,
    outside: "That chat had read a file or web page, so these may not be your words. Trust it only if you agree with all of it. New chats will no longer be told where it came from.",
    outsidePinned: "It is pinned, so new chats read it first.",
    unpinned: "New chats no longer read it first. To turn this on again, trust it first.",
    switch: "Read this first in every new chat",
    pinsFull: (n: number) => `${n} memories are read first here already. Turn one off to use this.`,
    delete: "Delete",
    cancel: "Cancel",
    save: "Save",
    trust: "Trust it",
    count: (n: number) => `${n} / 500`,
    ask: "Delete this memory? It can’t be undone.",
    deleted: "Memory deleted.",
    undo: "Undo",
    finishFirst: "Save or cancel this one first.",
    error: {
      secret_detected: "This looks like a password or key, so it wasn’t saved. Bots would read it in every new chat.",
      memory_full: "There’s no room for this one. Delete one you no longer need, or make this shorter.",
      memory_store_full: "Memory on this Mac is full. Delete one you no longer need.",
      memory_not_found: "This memory was already deleted.",
      memory_too_long: "This is too long. Keep it under 500 characters.",
      memory_not_allowed: "This bot was deleted, so this can’t be saved. Copy your words if you need them.",
    } as Record<string, string>,
    saveFailed: "Couldn’t save this. Your words are still here.",
    pinFailed: "Saved, but couldn’t change what’s read first.",
    switchFailed: "Couldn’t change this. Try again.",
    switchUnreadable: "The memory file can’t be used right now. Nothing was changed.",
    deleteFailed: "Couldn’t delete this. Try again.",
    undoFailed: "Couldn’t bring it back. Try again.",
    trustFailed: "Couldn’t save this. Try again.",
    reads: "Show what a new chat reads",
    readsFor: (bot: string | undefined, folder: string | undefined) =>
      `For a new chat${bot ? ` with ${bot}` : ""}${folder ? ` in ${folder}` : ""}. Long or older memories are shortened here. The chat can look up the rest.`,
  },
  /** S11: the card for a note Codex suggests (docs/design/S11-memory/spec.md, Copy) */
  /** The context ring's name and tooltip (S13): the share used, then the tokens as "108k of 258k" */
  context: (percent: number, used: string, max: string) => `Context ${percent}% used · ${used} of ${max} tokens`,
  memo: {
    title: (folder: string) => `Remember this for ${folder}?`,
    titleAll: "Remember this for all chats?",
    suggests: (engine: string) => `${engine} suggests a memory: `,
    note: (folder: string) => `Nothing is saved unless you accept. It goes to new Codex and Claude chats in ${folder} only.`,
    noteAll: "Nothing is saved unless you accept. It goes to all new Codex and Claude chats.",
    more: (n: number) => `${n} more suggestion${n === 1 ? "" : "s"} after this one`,
    full: (scope: string) => `Memory for ${scope} is full (8,192 bytes). Shorten or delete a memory on the Memory page, then try again.`,
    storeFull: "All memory on this Mac is full (4 MiB). Delete memories you don’t need on the Memory page, then try again.",
    allChats: "all chats",
    secret: "This looks like a key or token, so it wasn’t saved. Keep secrets out of memory: Codex and Claude would read it in every new chat.",
    failed: (reason: string) => `Couldn’t save the memory: ${reason}`,
    reason: {
      memory_unsafe: "the app couldn’t write its memory file",
      memory_store_full: "all memory is full",
      memory_too_long: "a memory is at most 500 characters",
      memory_empty: "the memory is empty",
      folder_refused: "this folder can’t be used now",
      other: "something went wrong",
    } as Record<string, string>,
    dismiss: "Dismiss",
    edit: "Edit",
    accept: "Accept",
    tryAgain: "Try again",
    save: "Save memory",
    field: "Memory",
    count: (n: number) => `${n} / 500`,
    saved: "Saved to memory",
    dismissed: "Dismissed",
    gone: "Not saved: the suggestion closed",
    /** S28: the lines a memory tool leaves in the chat (docs/design/S28-memory, direction A) */
    line: {
      saved: "Saved to memory",
      savedAll: "Saved to memory for all chats",
      notSaved: "Not saved to memory",
      cancelled: "Cancelled",
      undo: "Undo",
      undoing: "Undoing…",
      removed: "Removed",
      /** Undo after you edited it: asks first */
      editedAsk: "You edited this memory since it was saved. Remove it anyway?",
      editedYes: "Remove",
      editedNo: "Keep",
      undoFailed: "Couldn’t remove it",
      read: (n: number) => `${n} ${n === 1 ? "memory" : "memories"}`,
      readVerb: "Read",
      openMemory: "Open Memory",
      /** Thoth sets this when the turn read a file or web page; it never says which (Rust keeps one flag) */
      tag: "from file or web",
      tagWhy: "Saved after this turn read a file or web page",
      /** A refused save, by Rust's error kind; never the model’s words */
      refused: {
        secret_detected: "Not saved to memory: it looked like a key or token.",
        memory_full: (scope: string) => `Not saved to memory: memory for ${scope} is full.`,
        memory_store_full: "Not saved to memory: all memory on this Mac is full.",
        memory_not_allowed: "Not saved to memory: this turn read a file or web page, and a chat with no folder saves for all chats.",
        memory_turn_limit: "Not saved to memory: at most 3 memories a turn.",
        memory_too_long: "Not saved to memory: a memory is at most 500 characters.",
        memory_empty: "Not saved to memory: it was empty.",
        other: "Not saved to memory.",
      } as Record<string, string | ((scope: string) => string)>,
    },
    /** S28: the card of the model's save for all chats (Cancel is the default) */
    all: {
      title: "Save to memory for all chats?",
      cancel: "Cancel",
      save: "Save",
      /** the buttons' names for a screen reader: the visible word first, then what it does */
      cancelLabel: "Cancel: don’t save to memory",
      saveLabel: "Save to memory for all chats",
      tryAgainLabel: "Try again: save to memory for all chats",
      noFolder: "This chat has no folder, so every new chat will read it.",
    },
  },

  /** S15: Claude text chats (docs/design/S15-claude-ui/spec.md) */
  engine: { codex: "Codex", claude: "Claude" },
  claude: {
    download: "Download Claude",
    checking: "Checking Claude…",
    unsupported: "Claude requires a Mac with Apple silicon",
    startFailed: "Claude couldn’t start. Choose a model to try again.",
    boxLabel: "Message Claude",
    placeholder: "Ask Claude",
    answerFailed: { title: "Claude couldn’t answer", body: "Send again to try once more." },
    // the model's safeguards declined the message: no button, the same text would be declined again
    refused: { title: "Claude declined this message", body: "Try asking in a different way, or switch to another model." },
    // a send that failed before Claude got the message (it did not start): not an answer that failed (UX/UI)
    modelFailed: { title: "Claude couldn’t start the new model", body: "This chat is still on its old model. Send again to get a reply from it." },
    startFailedCard: { title: "Claude couldn’t start", body: "Claude didn’t get your message. Send again, or start a new chat if this keeps happening." },
    /** The Claude group's one state row in the model picker (§1) */
    row: {
      out: { title: "Sign in to use Claude…", note: "Uses your own Claude account" },
      downloading: { title: "Downloading Claude…", note: "Sign-in comes next. You can keep using Codex." },
      failed: { title: "Couldn’t download Claude", note: "Check the connection, then click to try again" },
    },
    /** S37: in the sign-in card's place when a saved chat only lacks the Claude program (an app update pins a new one) */
    update: {
      title: "Download Claude",
      body: "This version of Thoth needs a newer Claude, about 160\u00a0MB.",
      failed: "Couldn’t download Claude.",
      placeholder: "Download Claude to send",
      status: "Update needed",
      /** closes the card; the download goes on */
      hide: "Hide",
    },
    /** The sign-in card (§2): a button, the browser, back to the app; nothing to paste */
    signIn: {
      title: "Sign in to Claude",
      body: "Thoth uses your own Claude account. If you’re signed in to claude.ai in your browser, just click Authorize there. No password to type.",
      waitingBody: "Finish signing in in your browser, then come back to Thoth.",
      button: "Sign in with browser",
      waiting: "Waiting for the browser…",
      cancel: "Cancel",
      retry: "Try again",
      failed: "Sign-in didn’t finish.",
      /** Claude can't keep the login on this computer */
      notKept: "Claude couldn’t save your sign-in on this Mac, so you’re not signed in.",
      placeholder: "Sign in to Claude to send",
      status: "Not signed in",
    },
    /** When Claude closes (§3): fixed text, never the raw error. `lost`: the chat really can't go on; `stopfail`: it
     *  goes on with the next message */
    closed: {
      lost: { title: "Claude closed this chat", body: "Claude can’t continue this chat. Start a new chat to keep going." },
      stopfail: { title: "Claude didn’t stop in time", body: "Thoth closed it. Send a message to keep going." },
      full: { title: "3 Claude chats are answering", body: "Claude answers up to 3 chats at a time. Send again when one finishes. Your message is still in the box." },
    },
    emptyTitle: "Ask Claude anything",
    emptyTextOnly: "Claude replies with text only. It can’t run commands or read files on this Mac.",
  },

  /** S18 L3: the Notes page (docs/design/S18-sidebar-memory/spec.md §3; owner saw notes-new, notes-access) */
  /** The Notes page keeps the rest of its words in `notes.ts` (a lazy chunk); only the button is here */
  notes: { page: "Notes" },
  /** S34: the same for the Links page (`links.ts`) */
  links: { page: "Links" },
} as const;

export type GroupKey = keyof typeof T.list.group;
