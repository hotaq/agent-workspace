// The words of the Settings page (S27 PR 2, direction A, picked by the owner 2026-12-19). Apart from strings.ts like
// copy/notes.ts. The screen shows server names and status only, never a command, args, URL, env or header (rule 9).

export const S = {
  page: "Settings",
  close: "Close Settings",
  mcp: {
    title: "MCP servers",
    lead: "Claude can use these servers’ tools in a project folder you choose and in Default’s own folder. It asks you before every tool call.",
    empty: "No servers yet. Add one to let Claude use its tools, for example a notes server you run on this Mac.",
    foot: "Turning off, removing or changing a server stops open chats from using it. New servers and changes reach new Claude chats. Text-only chats use no servers.",
    /** On: switched on, no chat uses it now. Running: a chat uses it now (Lead, 2026-12-19) */
    status: { on: "On", running: "Running", failed: "Failed", off: "Off" },
    /** Why a server failed: fixed words by kind, never the server's own text */
    why: {
      start: "Couldn’t start: the program closed right away. Check it, then start a new chat.",
      tools: "Its tool list was refused. Check the server, then start a new chat.",
      other: "Couldn’t start. Check it, then start a new chat.",
    } as Record<string, string>,
    /** The list could not be read (UX/UI, review of #274) */
    loadFailed: "Couldn’t load the servers.",
    retry: "Try again",
    removed: "Removed",
    undo: "Undo",
    use: (name: string) => `Use ${name}`,
    edit: (name: string) => `Edit ${name}`,
    remove: (name: string) => `Remove ${name}`,
    editTip: "Edit",
    removeTip: "Remove",
    add: "Add a server",
    editHead: (name: string) => `Edit ${name}`,
    name: "Name",
    nameHint: "Letters, digits and -. Claude sees this name.",
    runs: "How it runs",
    program: "Program",
    programHint: "The full path. Thoth runs it in its own sandbox, outside Claude. Keep its code outside any folder you use for chats.",
    args: "Arguments",
    argsHint: "One per line.",
    vars: "Environment variables",
    varName: "Name",
    varValue: "Value",
    addVar: "Add a variable",
    removeVar: (name: string) => (name ? `Remove ${name}` : "Remove this row"),
    varsHint: "Only these variables reach the server. Values are hidden once saved.",
    /** A saved value: shown as set, with Replace only (Security, X2) */
    saved: "Program and arguments",
    set: "set",
    replace: "Replace",
    replaceOf: (what: string) => `Replace ${what}`,
    savedHint: "Saved values aren’t shown again. Replace one to change it.",
    /** The native confirmation comes next (rule 7); the app never draws it */
    next: "Next, your Mac asks you to confirm the full program line.",
    cancel: "Cancel",
    addServer: "Add server",
    save: "Save",
    removeServer: "Remove server",
    /** A field's error by kind (X4, rule 7): fixed words, never the raw message */
    error: {
      name_invalid: "Use letters, digits and - only, up to 64. No spaces.",
      name_reserved: "“thoth” is Thoth’s own server. Pick another name.",
      name_taken: "There’s a server with this name already.",
      program_missing: "There’s no program at this path.",
      program_unsafe: "Others can change this program. Use one only you can change.",
      program_shell: "Thoth doesn’t run a shell. Use the server’s own program.",
      var_not_allowed: "Thoth doesn’t pass this variable to servers. Remove it.",
      too_many: "You can have up to 8 servers. Remove one to add another.",
      declined: "Not saved: you didn’t confirm it on your Mac.",
      wait: "Not saved. Wait a few seconds, then save again.",
      bot_unsafe: "Bot settings can’t be read, so the server list can’t change until that’s fixed. You can still turn a server off.",
      other: "Couldn’t save. Nothing was changed.",
    } as Record<string, string>,
  },
};
