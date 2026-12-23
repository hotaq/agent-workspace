// The words of the bots sidebar, the Chats menu and the New bot page (S33 PR 6b). They say only what works in 6b: no
// sidebar folders (PR 7), no bot settings page (PR 8). Bot names and roles are the owner's text, shown as plain text.

export const B = {
  list: "Bots",
  search: "Search bots and chats",
  /** The field is short beside the traffic lights: its label and tooltip say the rest */
  searchShort: "Search",
  searchTitle: "Search bots and chats (⌘F)",
  clear: "Clear search",
  noMatch: (q: string) => `No bots or chats match “${q.trim()}”`,
  /** Before a found chat's bot, for screen readers */
  inBot: "in",
  newBot: "New bot",
  tabs: "Show",
  all: "All",
  unread: "Unread",
  noneUnread: { title: "No unread replies", body: "When a bot answers and you haven’t opened it yet, it shows here." },
  /** Only Default exists: what the owner sees first after the update */
  first: { title: "Make a bot for each kind of work", body: "Use + above. A bot keeps its own instructions, model and memory. Your chats so far stay with Default." },
  /** `bot_unsafe`: bots.json or assign.json was refused */
  unsafe: "Bot settings can’t be read; memory is off until fixed.",
  /** The file's name only, never its path */
  unsafeFile: (file: string) => `The file is ${file}.`,
  hidden: (n: number) => (n === 1 ? "1 bot chat is hidden until this is fixed." : `${n} bot chats are hidden until this is fixed.`),
  orphans: (n: number) => (n === 1 ? "1 chat is hidden: its bot isn’t in the list. It isn’t deleted." : `${n} chats are hidden: their bot isn’t in the list. They aren’t deleted.`),
  /** The one row when assign.json is refused: no one knows whose a chat is, so it is not called Default */
  allChats: "All chats",
  unknownBot: "Unknown bot",
  listFailed: "Couldn’t load your bots.",
  /** A new chat of a bot was not made */
  cantStart: "Couldn’t start this chat",
  /** `bot_list`'s `broken`: the file's name only */
  broken: {
    "layout.json": "Pins and folders are off until layout.json is fixed.",
    "seen.json": "Unread counts are off until seen.json is fixed.",
    "mcp.json": "New bots are off until mcp.json is fixed.",
  } as Record<string, string>,
  retry: "Try again",
  replies: (n: number) => (n === 1 ? "1 unread reply" : `${n} unread replies`),
  needs: "Needs you: ",
  more: (name: string) => `More for ${name}`,
  /** The row's menu, and the page's title (S33 PR 8c) */
  settings: "Bot settings",
  deleting: "Deleting…",
  unfinished: "Delete not finished",
  pin: "Pin to top",
  unpin: "Unpin",
  pinsFull: (max: number) => `${max} of ${max} pinned. Unpin one first.`,

  folders: "Folders",
  unassigned: "Unassigned",
  newFolder: "New folder",
  newFolderMore: "New folder…",
  folderName: "Folder name",
  folderKeys: "Enter saves · Esc cancels",
  moveToFolder: "Move to folder",
  moveHere: (name: string) => `Move to ${name}`,
  moreFolder: (name: string) => `More for folder ${name}`,
  rename: "Rename",
  cancel: "Cancel",
  deleteFolder: "Delete folder",
  deleteAsk: (name: string) => `Delete the folder ${name}?`,
  deleteNote: (bots: string[]) => `${bots.length > 0 ? `${new Intl.ListFormat("en").format(bots)} ${bots.length === 1 ? "moves" : "move"} to Unassigned. ` : ""}No bot or chat is deleted.`,
  /** A folder change that was not saved; `folderWhy` adds the reason when Rust's `kind` says one */
  folderFail: {
    new: "Couldn’t create the folder.",
    rename: "Couldn’t rename the folder.",
    delete: "Couldn’t delete the folder.",
    move: (bot: string) => `Couldn’t move ${bot}. It stays where it was.`,
  },
  folderWhy: {
    secret_detected: "That name looks like a key or token.",
    bot_too_many: "You already have 20 folders.",
  } as Record<string, string>,

  back: "Back to bots",
  chats: "Chats",
  chatsOf: (name: string) => `Chats: ${name}`,
  count: (n: number) => (n === 1 ? "1 chat" : `${n} chats`),
  newChat: "New chat",

  /** One line above the text box. `why` is a fixed sentence from T.folder.why or T.folder.inUse, never a raw message */
  folderSkipped: (folder: string, why: string) => `Couldn’t open ${folder}, so this chat has no folder. ${why}`,
  modelDiffers: (inUse: string, bot: string, wanted: string) => `Using ${inUse}: ${bot}’s ${wanted} isn’t available.`,
  botFolder: (bot: string) => `${bot}’s folder`,

  create: {
    title: "New bot",
    lead: "Name it and choose how its new chats start. It keeps its own memory, which starts empty, and it can’t read your notes. Its files go in its own folder in ~/Thoth/Bots.",
    full: (max: number) => `You have ${max} bots, the most Thoth can keep.`,
    close: "Close",
    colour: "Color",
    colours: ["Green", "Blue", "Purple", "Orange", "Gold", "Teal", "Pink"],
    name: "Name",
    role: "Role",
    roleHint: "Sets the mark’s shape. Pick one or type your own.",
    other: "Other…",
    otherNote: "Type your own role. The mark shows its first letter.",
    instructions: "Instructions",
    instructionsPlaceholder: "Optional. How it should answer, what it should always know.",
    used: (n: number, max: number) => `${n.toLocaleString("en-US")} / ${max.toLocaleString("en-US")}`,
    engine: "Engine",
    model: "Model",
    lastModel: "Last used model",
    thinking: "Thinking",
    cancel: "Cancel",
    submit: "Create bot",
    error: {
      name_empty: "Type a name.",
      name_long: "Names can be up to 40 characters.",
      name_secret: "This looks like a key or password. Use another name.",
      role_empty: "Pick a role or type one.",
      role_long: "Roles can be up to 24 characters.",
      role_secret: "This looks like a key or password. Use another role.",
      instructions_long: "Instructions can be up to 2,000 characters.",
      instructions_secret: "This looks like it has a key or password in it. Take it out to create the bot.",
      failed: "Couldn’t save the bot. Nothing was changed. Try again.",
    },
  },
  /** The 7 preset roles (docs/design/S33-bots/avatars.md) with the one line each has in the Role list */
  roles: [
    ["General", "The plain Thoth mark"],
    ["Code", "Code brackets"],
    ["Research", "Magnifier"],
    ["Writing", "Pen"],
    ["Planning", "Calendar"],
    ["Data", "Bar chart"],
    ["Study", "Open book"],
  ],
} as const;
