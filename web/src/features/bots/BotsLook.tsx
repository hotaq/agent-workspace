// The look of the bots sidebar and the bot's chat header (S33 PR 6b, direction D2; docs/design/S33-bots/). Props only: no
// IPC and no rule lives here. The only state is which menu is open. The app keeps its own <nav className="chats bots">
// and <header>; these are what goes inside them.
import "./bots.css";
import { type KeyboardEvent, type ReactNode, useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { B } from "../../copy/bots.ts";
import { focusWithDeferredRing } from "../../ui/focus.ts";
import { Chevron, Glyph } from "../../ui/icons.tsx";
import { BotAvatar, type BotColour } from "./BotAvatar.tsx";

export type BotRowData = {
  id: string; name: string; role: string; colour: BotColour; pinned?: boolean;
  /** The newest chat's last line and its time, both ready to show */
  preview?: string; time?: string;
  /** Unread replies in this bot's chats */
  unread?: number;
  /** One of its chats waits for the owner's answer */
  needs?: boolean;
};
export type BotTab = "all" | "unread";
export type BotChat = { id: string; title: string; time?: string; unread?: boolean };

/** One open menu: focus goes in, arrows, Home and End move, Esc or a press outside closes, focus returns to what opened it */
function useMenu() {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLElement | null>(null);
  const menu = useRef<HTMLDivElement>(null);
  const from = useRef<HTMLElement | null>(null);
  const items = () => [...(menu.current?.querySelectorAll<HTMLElement>("[role^=menuitem]") ?? [])];
  const show = (opener: HTMLElement | null) => {
    from.current = opener;
    setOpen(true);
  };
  const hide = (showRing = false) => {
    setOpen(false);
    if (from.current?.isConnected) focusWithDeferredRing(from.current, { showRing });
  };
  useLayoutEffect(() => {
    if (!open) return;
    menu.current?.scrollIntoView?.({ block: "nearest" });
    (menu.current?.querySelector<HTMLElement>("[aria-checked=true]") ?? items()[0])?.focus();
  }, [open]);
  useEffect(() => {
    if (!open) return;
    const outside = (e: PointerEvent) => {
      if (e.target instanceof Node && !menu.current?.contains(e.target) && !from.current?.contains(e.target)) setOpen(false);
    };
    document.addEventListener("pointerdown", outside);
    return () => document.removeEventListener("pointerdown", outside);
  }, [open]);
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation(); // closes the menu only, never stops a turn
      hide(true);
    } else if (e.key === "Tab") setOpen(false);
    else if (["ArrowUp", "ArrowDown", "Home", "End"].includes(e.key)) {
      e.preventDefault();
      const all = items();
      const at = all.indexOf(document.activeElement as HTMLElement);
      const to = e.key === "Home" ? 0 : e.key === "End" ? all.length - 1 : (at + (e.key === "ArrowUp" ? -1 : 1) + all.length) % all.length;
      all[to]?.focus();
    }
  };
  return { open, show, hide, root, menu, onKeyDown };
}

/** The list's top row: search, then + for a new bot. `creating`: the New bot page is open. `canCreate` false: the bot file can't be read. */
export const BotsTop = ({ query, onQuery, onNew, creating = false, canCreate = true }: {
  query: string; onQuery: (text: string) => void; onNew: () => void; creating?: boolean; canCreate?: boolean;
}) => (
  <div className="chats-top bots-top">
    <label className="bot-search">
      <Glyph name="search" />
      <input type="search" value={query} placeholder={B.search} aria-label={B.search} autoComplete="off" spellCheck={false} onChange={(e) => onQuery(e.target.value)} />
    </label>
    <button type="button" className="icon" aria-label={B.newBot} title={B.newBot} aria-current={creating ? "page" : undefined} disabled={!canCreate} onClick={onNew}><Glyph name="plus" /></button>
  </div>
);

/** All / Unread. The count is the number of bots with an unread reply. */
export const BotTabs = ({ tab, unread, panel, onTab }: { tab: BotTab; unread: number; panel: string; onTab: (tab: BotTab) => void }) => (
  <div className="bot-tabs" role="tablist" aria-label={B.tabs} onKeyDown={(e) => {
    if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(e.key)) return;
    e.preventDefault();
    const to = e.key === "Home" ? 0 : e.key === "End" ? 1 : tab === "all" ? 1 : 0;
    e.currentTarget.querySelectorAll<HTMLElement>("[role=tab]")[to]?.focus();
    onTab(to === 0 ? "all" : "unread");
  }}>
    {(["all", "unread"] as const).map((t) => (
      <button key={t} type="button" role="tab" aria-selected={tab === t} aria-controls={panel} tabIndex={tab === t ? 0 : -1} onClick={() => onTab(t)}>
        {B[t]}{t === "unread" && unread > 0 && <span className="bot-count">{unread}</span>}
      </button>
    ))}
  </div>
);

const LONG_PRESS_MS = 500;

/** One bot: a row, or a tile when `tile`. Right-click, a long press and the menu key open its menu; a row also has ⋯.
 *  `pinsFull`: the pin limit is reached, so Pin to top is off and says why. */
export function BotItem({ bot, current, tile = false, pinsFull, maxPins, onOpen, onPin }: {
  bot: BotRowData; current: boolean; tile?: boolean; pinsFull: boolean; maxPins: number;
  onOpen: () => void; onPin: (pinned: boolean) => void;
}) {
  const m = useMenu();
  const main = useRef<HTMLButtonElement>(null);
  const press = useRef<{ timer: number; fired: boolean }>({ timer: 0, fired: false });
  useEffect(() => () => clearTimeout(press.current.timer), []);
  const n = bot.unread ?? 0;
  const off = !bot.pinned && pinsFull;
  const endPress = () => clearTimeout(press.current.timer);
  const av = <BotAvatar role={bot.role} colour={bot.colour} size={tile ? 48 : 28} unread={n} needs={bot.needs} />;
  const said = n > 0 && <span className="sr">, {B.replies(n)}</span>;
  return (
    <li className={tile ? "bot-pin" : "bot-item"} data-open={m.open || undefined}
      onContextMenu={(e) => {
        e.preventDefault();
        endPress();
        m.show(main.current);
      }}>
      <button type="button" ref={main} className={tile ? "bot-tile" : "bot-row"} data-bot={bot.id} data-unread={n > 0 || undefined} aria-current={current ? "true" : undefined}
        onKeyDown={(e) => {
          if (e.key !== "ContextMenu" && !(e.key === "F10" && e.shiftKey)) return;
          e.preventDefault();
          m.show(main.current);
        }}
        onPointerDown={(e) => {
          press.current.fired = false;
          if (e.pointerType === "mouse") return;
          press.current.timer = window.setTimeout(() => {
            press.current.fired = true;
            m.show(main.current);
          }, LONG_PRESS_MS);
        }}
        onPointerUp={endPress} onPointerCancel={endPress} onPointerLeave={endPress}
        onClick={() => {
          if (press.current.fired) press.current.fired = false; // the end of a long press opens nothing
          else onOpen();
        }}>
        {av}
        {tile ? <><b title={bot.name}>{bot.name}</b><span className="bot-tag">{bot.role}</span>{bot.needs && <span className="sr">, {B.needs}</span>}{said}</> : (
          <span className="t">
            <span className="l1"><b title={bot.name}>{bot.name}</b><span className="bot-tag">{bot.role}</span>{bot.time && <time>{bot.time}</time>}</span>
            <span className="l2">{bot.needs && <strong>{B.needs}</strong>}{bot.preview}{said}</span>
          </span>
        )}
      </button>
      {!tile && (
        <button type="button" className="icon bot-more" aria-label={B.more(bot.name)} title={B.more(bot.name)} aria-haspopup="menu" aria-expanded={m.open}
          onClick={(e) => (m.open ? m.hide(e.detail === 0) : m.show(e.currentTarget))}><Glyph name="more" /></button>
      )}
      {m.open && (
        <div ref={m.menu} className="menu bot-menu" role="menu" aria-label={bot.name} onKeyDown={m.onKeyDown}>
          {/* at the limit it stays focusable, so the reason is read */}
          <button type="button" className="mi" role="menuitem" tabIndex={-1} aria-disabled={off || undefined} onClick={(e) => {
            if (off) return;
            m.hide(e.detail === 0);
            onPin(!bot.pinned);
          }}>
            <span className="txt">{bot.pinned ? B.unpin : B.pin}{off && <small>{B.pinsFull(maxPins)}</small>}</span>
          </button>
        </div>
      )}
    </li>
  );
}

/** Everything between the top row and the bottom bar. `bots` come in list order. `children`: the search results, shown in
 *  place of the list. `unsafe`: `bot_unsafe`; the caller still passes the Default row, so every chat stays in reach. */
export function BotList({ bots, current, tab, maxPins = 3, unsafe = false, children, onTab, onOpen, onPin, onRetry }: {
  bots: BotRowData[]; current: string | null; tab: BotTab; maxPins?: number; unsafe?: boolean; children?: ReactNode;
  onTab: (tab: BotTab) => void; onOpen: (id: string) => void; onPin: (id: string, pinned: boolean) => void; onRetry: () => void;
}) {
  const panel = useId();
  const root = useRef<HTMLDivElement>(null);
  /** The bot just pinned or unpinned: it moves to the other list, and focus goes with it */
  const moved = useRef<{ id: string; pinned: boolean } | null>(null);
  useLayoutEffect(() => {
    const to = moved.current;
    if (!to || !bots.some((b) => b.id === to.id && !!b.pinned === to.pinned)) return;
    moved.current = null;
    const el = [...(root.current?.querySelectorAll<HTMLElement>("[data-bot]") ?? [])].find((e) => e.dataset.bot === to.id);
    if (el && document.activeElement === document.body) return focusWithDeferredRing(el, { preventScroll: false });
  }, [bots]);

  const pins = bots.filter((b) => b.pinned);
  const waiting = bots.filter((b) => (b.unread ?? 0) > 0);
  const only = bots.length === 1;
  const item = (b: BotRowData, tile = false) => (
    <BotItem key={b.id} bot={b} tile={tile} current={b.id === current} pinsFull={pins.length >= maxPins} maxPins={maxPins} onOpen={() => onOpen(b.id)}
      onPin={(pinned) => {
        moved.current = { id: b.id, pinned };
        onPin(b.id, pinned);
      }} />
  );
  return (
    <div className="bot-list" ref={root}>
      {unsafe && <div className="bot-unsafe" role="alert"><p>{B.unsafe}</p><button type="button" className="act quiet" onClick={onRetry}>{B.retry}</button></div>}
      {children ?? <>
        {!only && <BotTabs tab={tab} unread={waiting.length} panel={panel} onTab={onTab} />}
        <div id={panel} {...(!only && { role: "tabpanel", "aria-label": B[tab] })}>
          {only || tab === "all" ? <>
            {pins.length > 0 && <ul className="bot-pins">{pins.map((b) => item(b, true))}</ul>}
            <ul>{bots.filter((b) => !b.pinned).map((b) => item(b))}</ul>
            {only && !unsafe && <div className="bot-first"><b>{B.first.title}</b>{B.first.body}</div>}
          </> : waiting.length > 0 ? <ul>{waiting.map((b) => item(b))}</ul>
            : <div className="bot-none"><b>{B.noneUnread.title}</b>{B.noneUnread.body}</div>}
        </div>
      </>}
    </div>
  );
}

/** "Chats ▾" in the header: this bot's chats, newest first, then New chat. `chat` null: a chat with no message yet. */
export function ChatsMenu({ bot, chats, chat, onOpen, onNew }: {
  bot: string; chats: BotChat[]; chat: string | null; onOpen: (id: string) => void; onNew: () => void;
}) {
  const m = useMenu();
  const title = chats.find((c) => c.id === chat)?.title ?? B.newChat;
  return (
    <span className="bot-chats">
      <button type="button" className="bot-chats-btn" aria-haspopup="menu" aria-expanded={m.open} aria-label={`${B.chats}: ${title}, ${B.count(chats.length)}`} title={title}
        onClick={(e) => (m.open ? m.hide(e.detail === 0) : m.show(e.currentTarget))}>
        <span className="nm wide">{title}</span><span className="wide n">· {B.count(chats.length)}</span><span className="narrow">{B.chats}</span><Chevron to="down" />
      </button>
      {m.open && (
        <div ref={m.menu} className="menu bot-menu chats-of" role="menu" aria-label={B.chatsOf(bot)} onKeyDown={m.onKeyDown}>
          <div className="menu-label" aria-hidden="true">{B.chatsOf(bot)}</div>
          <div className="rows" role="none">
            {chats.map((c) => (
              <button key={c.id} type="button" className="mi" role="menuitemradio" aria-checked={c.id === chat} tabIndex={-1} data-unread={c.unread || undefined} onClick={(e) => {
                m.hide(e.detail === 0);
                onOpen(c.id);
              }}>
                <span className="ck">{c.id === chat && <Glyph name="ok" />}</span>
                <span className="tt">{c.title}</span>{c.unread && <span className="sr">{B.unreadMark}</span>}
                {c.time && <time>{c.time}</time>}
              </button>
            ))}
          </div>
          {chats.length > 0 && <hr />}
          <button type="button" className="mi" role="menuitem" tabIndex={-1} onClick={(e) => {
            m.hide(e.detail === 0);
            onNew();
          }}><span className="ck"><Glyph name="plus" /></span><span className="tt">{B.newChat}</span><span className="key">⌘N</span></button>
        </div>
      )}
    </span>
  );
}

/** Inside the chat's <header>: whose chat this is and its Chats menu. `onBack`: the narrow window's way back to the list. */
export const BotHead = ({ bot, onBack, ...menu }: {
  bot: Pick<BotRowData, "name" | "role" | "colour" | "needs">; onBack?: () => void;
  chats: BotChat[]; chat: string | null; onOpen: (id: string) => void; onNew: () => void;
}) => (
  <>
    {onBack && <BackButton onBack={onBack} />}
    <span className="bot-who"><BotAvatar role={bot.role} colour={bot.colour} size={24} needs={bot.needs} /><b>{bot.name}</b><span className="bot-tag">{bot.role}</span></span>
    <ChatsMenu bot={bot.name} {...menu} />
  </>
);

export const BackButton = ({ onBack }: { onBack: () => void }) => (
  <button type="button" className="icon bot-back" aria-label={B.back} title={B.back} onClick={onBack}><Chevron to="right" /></button>
);

/** One line above the text box: the folder was skipped, or the model in use is not the bot's. Text from B.folderSkipped / B.modelDiffers. */
export const BotNote = ({ text }: { text: string }) => <p className="bot-note" role="status">{text}</p>;
