// What Rust's `bot_list` answers (S33 PR 6a), and what the sidebar shows of it (PR 6b). No IPC here: the window asks.
import { B } from "../../copy/bots.ts";
import { T } from "../../copy/strings.ts";
import type { ChatRow } from "../chat/chat.ts";
import type { BotColour } from "./BotAvatar.tsx";
import type { BotFile, BotRowData } from "./BotsLook.tsx";

export const DEFAULT_BOT = "default";
/** The most Rust keeps (bots/mod.rs MAX_BOTS), Default not counted */
export const MAX_BOTS = 20;
/** Where a row's unread count sits (6b-look.md "A or B"): the owner has not answered, B for now */
export const COUNT_AT = "end" as const;

export type Bot = { id: string; name: string; role: string; color: number; engine?: string; model?: string; effort?: string; folder?: string; deleting?: boolean };
export type BotInfo = Bot & { latest?: ChatRow & { folder?: string }; chats: number; unread: number };
export type BotListing = { bots: BotInfo[]; pins: string[]; unsafe?: string; hidden: number; broken: string[]; partial: boolean };

/** A chat with no bot named is Default's */
export const botOf = (r: { bot?: string }) => r.bot ?? DEFAULT_BOT;

const DEFAULT: BotInfo = { id: DEFAULT_BOT, name: "Default", role: "General", color: 8, chats: 0, unread: 0 };

/** The bots to show. Before `bot_list` answers (or when it cannot): Default alone. A refused file that is not bots.json
 *  says nothing about whose a chat is: one row, "All chats", never "Default" (I32, I36). */
export function shownBots(list: BotListing | null): BotInfo[] {
  const bots = (list?.bots ?? []).filter((b) => !b.deleting);
  const first = bots.find((b) => b.id === DEFAULT_BOT) ?? DEFAULT;
  if (list?.unsafe && list.unsafe !== "bots.json") return [{ ...first, name: B.allChats, role: "" }];
  return bots.length > 0 ? bots : [first];
}

/** The refused file as the notice names it: its name only, never a path */
export const refusedFile = (list: BotListing | null) => list?.unsafe?.split(/[/\\]/).pop() as BotFile | undefined;

const when = (sec: number, now: number) => {
  const d = new Date(sec * 1000);
  return d.toDateString() === new Date(now).toDateString()
    ? `${d.getHours()}:${String(d.getMinutes()).padStart(2, "0")}`
    : d.toLocaleDateString("en-US", { month: "short", day: "numeric" });
};

/** `latest`: the bot's newest chat the screen knows */
export function botRows(list: BotListing | null, latest: (bot: string) => ChatRow | undefined, now: number): BotRowData[] {
  return shownBots(list).map((b) => {
    const chat = latest(b.id);
    return {
      id: b.id,
      name: b.name,
      role: b.role,
      colour: (b.color >= 1 && b.color <= 8 ? b.color : 8) as BotColour,
      pinned: list?.pins.includes(b.id),
      preview: chat ? chat.title || T.list.newChat : undefined,
      time: chat ? when(chat.updatedAt, now) : undefined,
      unread: b.unread,
    };
  });
}

/** A bot's chats: what `bot_chats` answered, with the screen's own rows over it (they know new titles and new chats),
 *  newest first. `gone`: chats deleted or archived since. */
export function botChats(asked: ChatRow[], rows: ChatRow[], gone: Set<string>): ChatRow[] {
  const seen = new Set(rows.map((r) => r.chat));
  const more = new Map(asked.filter((r) => !gone.has(r.chat) && !seen.has(r.chat)).map((r) => [r.chat, r]));
  // the list's own order (Rust's, newest first), as a search shows it; sorted only once a chat from further back joins
  return more.size === 0 ? rows : [...rows, ...more.values()].sort((a, b) => b.updatedAt - a.updatedAt);
}
