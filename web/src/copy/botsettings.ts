// The words of the Bot settings page (S33 PR 8c). A file of its own: they load with the page. Names are the owner's text,
// shown as plain text.

const chats = (n: number) => (n === 1 ? "1 chat" : `${n} chats`);
/** "Default, Code review and Study"; more than three: the first two and how many more */
const named = (names: string[]) => new Intl.ListFormat("en-GB").format(names.length > 3 ? [...names.slice(0, 2), `${names.length - 2} more`] : names);
/** Why chats were not deleted, by Rust's kind; a kind not named here gives no reason, never the raw word */
const reasons: Record<string, string> = {
  busy: "a chat is still answering",
  not_signed_in: "Codex is signed out",
  not_listed: "Codex couldn’t find them where Thoth keeps its chats",
};

export const BS = {
  close: "Close",
  lead: "Changes save as you go. New chats start with them.",
  defaultLead: "Default is the bot Thoth starts with. You can change only its place in the list.",
  identity: "Identity",
  inList: "In the list",
  folder: "Folder",
  pin: "Pin to the top",
  pinNote: (max: number) => `Up to ${max} pinned bots, shown large above the folders`,
  engine: "Engine",
  engineWhy: (name: string) => `What a new ${name} chat starts with. You can still change it in a chat.`,
  notesAndFolder: "Notes and folder",
  notes: "Notes",
  notesWhy: "What this bot sees in each category. Notes you haven’t shared stay hidden.",
  /** I19 */
  notesLater: "Taking a note away applies to new messages only. What a chat already got stays in it.",
  notesNone: "No categories yet. Put a note in a category first.",
  /** what a category above gives; `more`: this row gives more than that */
  notesFrom: (level: string, parent: string, more: boolean) => more ? `${parent} already gives ${level}. To go below that, change ${parent}.` : `${level}, from ${parent}. To lower it, change ${parent}.`,
  notesDefault: "Set in Notes, under Who sees it.",
  notesCount: (n: number, shared: number) => `${n === 1 ? "1 note" : `${n} notes`} · ${shared} shared`,
  memory: "Memory",
  openMemory: "Open memory",
  memoryWhy: (bot: string) => `Only ${bot} reads and saves these. Memory for All chats stays shared by every bot.`,
  workFolder: "Work folder",
  ownLater: "Its own, in ~/Thoth/Bots. Made at its first chat.",
  chooseAnother: "Choose another…",
  change: "Change",
  useOwn: "Use bot’s folder",
  mcp: "MCP servers",
  mcpClaude: "Servers this bot can use in a project folder you choose. They stay off in the bot’s own folder. It asks before every tool call.",
  mcpCodex: "Codex bots can’t use servers yet. These apply if you switch it to Claude.",
  mcpNone: "No servers yet. Add them in Settings.",
  mcpOff: "Off in Settings",
  mcpUnusable: "Can’t be used. See Settings.",
  usedBy: (names: string[]) => `With Claude: ${named(names)}`,
  use: (server: string) => `Use ${server}`,
  saved: "Saved",
  failed: "Couldn’t save this change. Try again.",
  secretInstructions: "This looks like it has a key or password in it. Take it out to save.",

  deleteLead: "Deleting this bot also deletes its chats and memory. This can’t be undone.",
  deleteOpen: "Delete bot…",
  ask: (name: string) => `Delete ${name}?`,
  /** `n` undefined: the chats could not all be counted */
  askText: (n: number | undefined, folders: string[]) => {
    const what = n === undefined ? "All its chats, archived ones included, and its memory"
      : n === 0 ? "Its memory" : n === 1 ? "1 chat and its memory" : `${n} chats, archived ones included, and its memory`;
    const [own, project] = folders;
    const kept = !own ? "" : !project ? ` So does the folder ${own}, with all its files.` : ` So do the folders ${own} and ${project}, with all their files.`;
    return `${what} will be deleted. This can’t be undone. Your notes stay.${kept}`;
  },
  typeName: (name: string) => `Type ${name} to confirm`,
  cancel: "Cancel",
  delete: (n: number | undefined) => (n === undefined ? "Delete bot and its chats" : n === 0 ? "Delete bot" : `Delete bot and ${chats(n)}`),
  deleting: "Deleting…",
  nothingChanged: "Couldn’t delete the bot. Nothing was changed.",
  /** the list could not be read after the failure, so what changed is not known */
  deleteFailed: "Couldn’t delete the bot.",
  unfinishedTitle: "Delete not finished",
  unfinished: "Deleting this bot didn’t finish, so it can’t be used. Try again to finish.",
  left: (n: number, why: string[]) => {
    const said = why.map((w) => reasons[w]).filter(Boolean);
    return `${chats(n)} couldn’t be deleted${said.length > 0 ? `: ${new Intl.ListFormat("en-GB").format(said)}` : ""}. This bot can’t be used until the delete is finished.`;
  },
  /** under a change the work folder refused; the folder's own row says why */
  checkFolder: "Not saved. Check the work folder.",
  /** I71: said from the first answer until the delete is finished, as a later answer no longer knows */
  codexPart: "Even after that, part of a chat may stay in Codex.",
  retry: "Try again",
};
