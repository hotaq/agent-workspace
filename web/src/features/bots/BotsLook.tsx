// The look of the bots sidebar and the bot's chat header (S33 PR 6b, direction D2; docs/design/S33-bots/). Props only: no
// IPC and no rule lives here. The only state is which menu or panel is open. The app keeps its own <nav className="chats bots">
// and <header>; these are what goes inside them.
import "./bots.css";
import { type Dispatch, type KeyboardEvent, type KeyboardEventHandler, type ReactNode, type Ref, type RefObject, type SetStateAction, useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { DRAG } from "../../app/titlebar.ts";
import { B } from "../../copy/bots.ts";
import { T } from "../../copy/strings.ts";
import { focusWithDeferredRing } from "../../ui/focus.ts";
import { Chevron, Glyph } from "../../ui/icons.tsx";
import { BotAvatar, type BotColour } from "./BotAvatar.tsx";

const CLEAR = <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M5 5l8 8M13 5l-8 8" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" /></svg>;

export type BotRowData = {
  /** An empty `role` shows no tag: only the "All chats" row of a refused assign.json has none */
  id: string; name: string; role: string; colour: BotColour; pinned?: boolean;
  /** The newest chat's last line and its time, both ready to show */
  preview?: string; time?: string;
  /** Unread replies in this bot's chats */
  unread?: number;
  /** One of its chats waits for the owner's answer */
  needs?: boolean;
};
export type BotTab = "all" | "unread";
/** Which bot file was refused (`bot_unsafe`) */
export type BotFile = "bots.json" | "assign.json";
/** One open menu (or panel, whose `items` are its rows): focus goes in, arrows, Home and End move, Esc or a press outside closes, focus returns to what opened it */
/** `control`: the app holds whether it is open (it stays open across a change of pane); `opener`: who gets focus back
 *  when it was not opened by a press */
function useMenu(sel = "[role^=menuitem]", control?: [boolean, Dispatch<SetStateAction<boolean>>], opener?: RefObject<HTMLElement | null>) {
  const own = useState(false);
  const [open, setOpen] = control ?? own;
  const menu = useRef<HTMLDivElement>(null);
  const from = useRef<HTMLElement | null>(null);
  const items = () => [...(menu.current?.querySelectorAll<HTMLElement>(sel) ?? [])];
  const show = (opener: HTMLElement | null) => {
    from.current = opener;
    setOpen(true);
  };
  const hide = (showRing = false) => {
    setOpen(false);
    const back = from.current ?? opener?.current;
    if (back?.isConnected) focusWithDeferredRing(back, { showRing });
  };
  useLayoutEffect(() => {
    if (!open) return;
    menu.current?.scrollIntoView?.({ block: "nearest" });
    (menu.current?.querySelector<HTMLElement>(".rows [aria-current=true]") ?? items()[0])?.focus();
  }, [open]);
  useEffect(() => {
    if (!open) return;
    const outside = (e: PointerEvent) => {
      if (e.target instanceof Node && !menu.current?.contains(e.target) && !(from.current ?? opener?.current)?.contains(e.target)) setOpen(false);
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
      const on = document.activeElement;
      const at = all.findIndex((i) => i === on || (i.parentElement?.tagName === "LI" && i.parentElement.contains(on))); // on a row's ⋯: that row
      const to = e.key === "Home" ? 0 : e.key === "End" ? all.length - 1 : (at + (e.key === "ArrowUp" ? -1 : 1) + all.length) % all.length;
      all[to]?.focus();
    }
  };
  /** Tab went out: it closes, and focus stays where it went. Not for what opened it: its own click closes it */
  const leave = (to: Element) => {
    if (to !== (from.current ?? opener?.current)) setOpen(false);
  };
  return { open, show, hide, leave, menu, onKeyDown };
}

/** The list's top row: search, + for a new bot, then `children`: the app's own hide-list button. `field` and `onFieldKey`: ⌘F's
 *  target and the app's fieldKey rules. `creating`: the New bot page is open. `canCreate` false: the bot file can't be read. */
export const BotsTop = ({ query, onQuery, onNew, creating = false, canCreate = true, field, onFieldKey, children }: {
  query: string; onQuery: (text: string) => void; onNew: () => void; creating?: boolean; canCreate?: boolean;
  field?: Ref<HTMLInputElement>; onFieldKey?: KeyboardEventHandler<HTMLInputElement>; children?: ReactNode;
}) => (
  <div className="chats-top bots-top" {...DRAG}>
    <label className="bot-search">
      {query === "" && <Glyph name="search" />}
      <input ref={field} type="search" value={query} placeholder={B.searchShort} aria-label={B.search} title={B.searchTitle} autoComplete="off" spellCheck={false} onChange={(e) => onQuery(e.target.value)} onKeyDown={onFieldKey} />
      {/* a press keeps focus in the field */}
      {query !== "" && <button type="button" className="icon" aria-label={B.clear} title={B.clear} onMouseDown={(e) => e.preventDefault()} onClick={() => onQuery("")}>{CLEAR}</button>}
    </label>
    <button type="button" className="icon" aria-label={B.newBot} title={B.newBot} aria-current={creating ? "page" : undefined} disabled={!canCreate} onClick={onNew}><Glyph name="plus" /></button>
    {children}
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
export function BotItem({ bot, current, tile = false, pinnable = true, pinsFull, maxPins, onOpen, onPin }: {
  bot: BotRowData; current: boolean; tile?: boolean; pinnable?: boolean; pinsFull: boolean; maxPins: number;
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
        if (!pinnable) return;
        e.preventDefault();
        endPress();
        m.show(main.current);
      }}>
      <button type="button" ref={main} className={tile ? "bot-tile" : "bot-row"} data-bot={bot.id} data-unread={n > 0 || undefined} aria-current={current ? "true" : undefined}
        onKeyDown={(e) => {
          if (!pinnable || (e.key !== "ContextMenu" && !(e.key === "F10" && e.shiftKey))) return;
          e.preventDefault();
          m.show(main.current);
        }}
        onPointerDown={(e) => {
          press.current.fired = false;
          if (!pinnable || e.pointerType === "mouse") return;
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
            <span className="l1"><b title={bot.name}>{bot.name}</b>{bot.role && <span className="bot-tag">{bot.role}</span>}{bot.time && <time>{bot.time}</time>}</span>
            {(bot.preview || bot.needs || n > 0) && <span className="l2"><span className="p">{bot.needs && <strong>{B.needs}</strong>}{bot.preview}{said}</span></span>}
          </span>
        )}
      </button>
      {!tile && pinnable && (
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

/** Everything between the top row and the bottom bar. `bots` come in list order. `broken`: other refused files, by name;
 *  `failed`: `bot_list` failed. `found`: a search is
 *  open: the bots whose name or role matches, then `chats`, the app's own rows (with ChatOwner) and notes. `unsafe`: the file
 *  that was refused; the caller passes one row: Default with only its own chats (bots.json), or "All chats" (assign.json, no
 *  one knows whose a chat is). `hidden`: how many bot chats Default's row leaves out. */
export function BotList({ bots, current, tab, maxPins = 3, unsafe, hidden = 0, broken = [], failed = false, found, onTab, onOpen, onPin, onRetry }: {
  bots: BotRowData[]; current: string | null; tab: BotTab; maxPins?: number; unsafe?: BotFile; hidden?: number; broken?: string[]; failed?: boolean;
  found?: { bots: BotRowData[]; chats: ReactNode };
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
    <BotItem key={b.id} bot={b} tile={tile} pinnable={!only} current={b.id === current} pinsFull={pins.length >= maxPins} maxPins={maxPins} onOpen={() => onOpen(b.id)}
      onPin={(pinned) => {
        moved.current = { id: b.id, pinned };
        onPin(b.id, pinned);
      }} />
  );
  return (
    <div className="bot-list" ref={root}>
      {unsafe && <div className="bot-unsafe" role="alert"><p>{B.unsafe} {B.unsafeFile(unsafe)}{hidden > 0 && ` ${B.hidden(hidden)}`}</p><button type="button" className="act quiet" onClick={onRetry}>{B.retry}</button></div>}
      {(failed || broken.length > 0) && <div className="bot-unsafe" role="alert">
        {failed && <p>{B.listFailed}</p>}
        {broken.map((f) => <p key={f}>{B.broken[f]}</p>)}
        <button type="button" className="act quiet" onClick={onRetry}>{B.retry}</button>
      </div>}
      {found ? <>
        {found.bots.length > 0 && <section aria-label={B.list}><h3 className="group label">{B.list}</h3><ul>{found.bots.map((b) => item(b))}</ul></section>}
        {found.chats}
      </> : <>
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

/** "Chats ▾" in the header: a panel with this bot's chats. `children` draws them: the app's own rows (ManagedChatRow, so each
 *  keeps its ⋯ with Rename, Archive and Delete), groups and notes; call `close` when a row opens its chat. `title` null: a
 *  chat with no message yet. `archived` true: the rows are the archived ones. `more`: older chats are left to load. */
export function ChatsPanel({ bot, title, count, archived = false, archivedCount, more = false, busy = false, newEnd, shown, children, onNew, onMore, onArchived, onShow }: {
  bot: string; title: string | null; count: number; archived?: boolean; archivedCount?: number; more?: boolean; busy?: boolean;
  /** The mark of the new chat that is not saved yet (Working, Done, Failed), as the bottom bar's New chat had */
  newEnd?: ReactNode;
  children: (close: () => void) => ReactNode;
  onNew: () => void; onMore: () => void; onArchived: (archived: boolean) => void;
  /** Whether it is open, when the app holds that */
  shown?: [boolean, Dispatch<SetStateAction<boolean>>];
  /** It opened: the app asks for the bot's chats */
  onShow?: () => void;
}) {
  const btn = useRef<HTMLButtonElement>(null);
  const m = useMenu(".row", shown, btn);
  useEffect(() => {
    if (m.open) onShow?.();
  }, [m.open]); // eslint-disable-line react-hooks/exhaustive-deps -- once an opening
  const name = title ?? B.newChat;
  const turned = useRef(false);
  useLayoutEffect(() => {
    if (!turned.current) return;
    turned.current = false;
    m.menu.current?.querySelector<HTMLElement>("[data-turn]")?.focus();
  }, [archived]);
  const turn = (to: boolean) => {
    turned.current = true;
    onArchived(to);
  };
  const close = () => m.hide();
  return (
    <span className="bot-chats">
      <button ref={btn} type="button" className="bot-chats-btn" aria-haspopup="dialog" aria-expanded={m.open} aria-label={`${B.chats}: ${name}, ${B.count(count)}`} title={name}
        onClick={(e) => {
          if (m.open) return m.hide(e.detail === 0);
          if (archived) onArchived(false);
          m.show(e.currentTarget);
        }}>
        <span className="nm wide">{name}</span><span className="wide n">· {B.count(count)}</span><span className="narrow">{B.chats}</span><Chevron to="down" />
      </button>
      {m.open && (
        <div ref={m.menu} className="menu bot-menu chats chats-of" role="dialog" aria-label={(bot ? B.chatsOf(bot) : B.chats)}
          onBlur={(e) => {
            if (e.relatedTarget && !e.currentTarget.contains(e.relatedTarget)) m.leave(e.relatedTarget);
          }}
          // a row's own menu, rename field and Delete question answer their keys first
          onKeyDown={(e) => {
            if (e.key !== "Tab" && !e.defaultPrevented && !(e.target instanceof HTMLInputElement)) m.onKeyDown(e);
          }}>
          {archived ? <button type="button" className="row back" data-turn onClick={() => turn(false)}><Chevron to="right" /><span className="title">{T.manage.archived}</span></button>
            : <button type="button" className="row" aria-current={title === null ? "true" : undefined} onClick={() => {
              close();
              onNew();
            }}><Glyph name="plus" /><span className="title">{B.newChat}</span>{newEnd}<span className="key">{T.list.newChatKeys}</span></button>}
          <div className="rows">
            {children(close)}
            {more && <button type="button" className="act quiet more" disabled={busy} onClick={onMore}>{T.list.more}</button>}
          </div>
          {!archived && <button type="button" className="row archived-row" data-turn onClick={() => turn(true)}>
            <span className="title">{T.manage.archived}</span>{archivedCount !== undefined && <span className="n"> · {archivedCount}</span>}
          </button>}
        </div>
      )}
    </span>
  );
}

/** At the end of a found chat's row: whose chat it is. Give it to ManagedChatRow's `end`, before the row's own mark. */
export const ChatOwner = ({ bot }: { bot: string }) => <span className="end bot-of"><span className="sr">, {B.inBot} </span><span title={bot}>{bot}</span></span>;

/** Inside the chat's <header>: whose chat this is and its Chats panel. `onBack`: the narrow window's way back to the list. */
export const BotHead = ({ bot, onBack, ...panel }: {
  bot: Pick<BotRowData, "name" | "role" | "colour" | "needs">; onBack?: () => void;
} & Omit<Parameters<typeof ChatsPanel>[0], "bot">) => (
  <>
    {onBack && <BackButton onBack={onBack} />}
    <span className="bot-who"><BotAvatar role={bot.role} colour={bot.colour} size={24} needs={bot.needs} /><b>{bot.name}</b>{bot.role && <span className="bot-tag">{bot.role}</span>}</span>
    <ChatsPanel bot={bot.name} {...panel} />
  </>
);

export const BackButton = ({ onBack }: { onBack: () => void }) => (
  <button type="button" className="icon bot-back" aria-label={B.back} title={B.back} onClick={onBack}><Chevron to="right" /></button>
);

/** One line above the text box: the folder was skipped, or the model in use is not the bot's. Text from B.folderSkipped / B.modelDiffers. */
export const BotNote = ({ text }: { text: string }) => <p className="bot-note" role="status">{text}</p>;
