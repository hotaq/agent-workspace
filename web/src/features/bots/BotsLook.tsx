// The look of the bots sidebar and the bot's chat header (S33 PR 6b, direction D2; docs/design/S33-bots/). Props only: no
// IPC and no rule lives here. The only state is which menu or panel is open. The app keeps its own <nav className="chats bots">
// and <header>; these are what goes inside them.
import "./bots.css";
import { type Dispatch, type KeyboardEventHandler, type PointerEvent as ReactPointerEvent, type ReactNode, type Ref, type SetStateAction, useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { DRAG } from "../../app/titlebar.ts";
import { B } from "../../copy/bots.ts";
import { T } from "../../copy/strings.ts";
import { focusWithDeferredRing } from "../../ui/focus.ts";
import { Chevron, Glyph } from "../../ui/icons.tsx";
import { BotAvatar, type BotColour } from "./BotAvatar.tsx";
import { type Folder, type FolderEdit, FolderGroup, NameField, type Retry, useBotDrag } from "./BotFolders.tsx";
import { useMenu, usePress } from "./useMenu.ts";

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
  /** One of its chats is running a turn that needs nothing from the owner */
  working?: boolean;
  /** It is being deleted, or a delete did not finish: the row says so and offers nothing but to open it */
  gone?: "deleting" | "unfinished";
};
export type BotTab = "all" | "unread";
/** Which bot file was refused (`bot_unsafe`) */
export type BotFile = "bots.json" | "assign.json";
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

/** Where a bot can be moved: the folders, the one it is in (`null`: none) */
type Move = { folders: Folder[]; in: string | null; onMove: (folder: string | null) => void; onNew: () => void };

/** One bot: a row, or a tile when `tile`. Right-click, a long press and the menu key open its menu; a row also has ⋯.
 *  `pinsFull`: the pin limit is reached, so Pin to top is off and says why. `move`: the menu has "Move to folder".
 *  `onSettings`: the menu has "Bot settings", also when nothing can be pinned.
 *  `onDrag`: the row can be dragged onto a folder; `source`: it is being dragged. */
export function BotItem({ bot, current, tile = false, pinnable = true, pinsFull, maxPins, move, source, onDrag, onOpen, onPin, onSettings }: {
  bot: BotRowData; current: boolean; tile?: boolean; pinnable?: boolean; pinsFull: boolean; maxPins: number;
  move?: Move; source?: boolean; onDrag?: (e: ReactPointerEvent) => void;
  onOpen: () => void; onPin: (pinned: boolean) => void; onSettings?: () => void;
}) {
  const m = useMenu();
  const main = useRef<HTMLButtonElement>(null);
  const menued = !bot.gone && (pinnable || !!onSettings);
  const press = usePress(() => m.show(main.current), menued);
  const [moving, setMoving] = useState(false);
  useEffect(() => {
    if (!m.open) setMoving(false);
  }, [m.open]);
  useLayoutEffect(() => {
    if (moving) m.menu.current?.scrollIntoView?.({ block: "nearest" });
  }, [moving]); // eslint-disable-line react-hooks/exhaustive-deps
  const n = bot.unread ?? 0;
  const off = !bot.pinned && pinsFull;
  const av = <BotAvatar role={bot.role} colour={bot.colour} size={tile ? 48 : 28} unread={n} needs={bot.needs} working={bot.working} />;
  const said = n > 0 && <span className="sr">, {B.replies(n)}</span>;
  return (
    <li className={tile ? "bot-pin" : "bot-item"} data-open={m.open || undefined} data-source={source || undefined} onContextMenu={press.context}>
      <button type="button" ref={main} className={tile ? "bot-tile" : "bot-row"} data-bot={bot.id} data-unread={n > 0 || undefined} aria-current={current ? "true" : undefined}
        {...press.on}
        onPointerDown={(e) => {
          press.on.onPointerDown(e);
          onDrag?.(e);
        }}
        onClick={() => {
          if (!press.ate()) onOpen();
        }}>
        {av}
        {tile ? <><b title={bot.name}>{bot.name}</b><span className="bot-tag" data-needs={bot.needs || undefined}>{bot.needs ? T.ask.status : bot.role}</span>{said}</> : (
          <span className="t">
            <span className="l1"><b title={bot.name}>{bot.name}</b>{bot.role && <span className="bot-tag">{bot.role}</span>}{bot.time && <time>{bot.time}</time>}</span>
            {bot.gone ? <span className="l2"><span className="p" data-gone={bot.gone}>{B[bot.gone]}</span></span>
              : (bot.preview || bot.needs || n > 0) && <span className="l2"><span className="p">{bot.needs && <strong>{B.needs}</strong>}{bot.preview}{said}</span></span>}
          </span>
        )}
        {bot.working && <span className="sr">, {T.status.working}</span>}
      </button>
      {!tile && menued && (
        <button type="button" className="icon bot-more" aria-label={B.more(bot.name)} title={B.more(bot.name)} aria-haspopup="menu" aria-expanded={m.open}
          onClick={(e) => (m.open ? m.hide(e.detail === 0) : m.show(e.currentTarget))}><Glyph name="more" /></button>
      )}
      {m.open && menued && (
        <div ref={m.menu} className="menu bot-menu" data-chat-action role="menu" aria-label={bot.name} onKeyDown={m.onKeyDown}>
          {/* at the limit it stays focusable, so the reason is read */}
          {pinnable && <button type="button" className="mi" role="menuitem" tabIndex={-1} aria-disabled={off || undefined} onClick={(e) => {
            if (off) return;
            m.hide(e.detail === 0);
            onPin(!bot.pinned);
          }}>
            <span className="txt">{bot.pinned ? B.unpin : B.pin}{off && <small>{B.pinsFull(maxPins)}</small>}</span>
          </button>}
          {move && <>
            <button type="button" className="mi" role="menuitem" tabIndex={-1} aria-expanded={moving} onClick={() => setMoving(!moving)}>
              <span className="txt">{B.moveToFolder}</span><Chevron to="right" />
            </button>
            {moving && (
              <div className="bot-sub" role="group" aria-label={B.folders}>
                {[...move.folders, null].map((f) => {
                  const to = f?.id ?? null;
                  return (
                    <button key={to ?? ""} type="button" className="mi" role="menuitemradio" aria-checked={to === move.in} tabIndex={-1} onClick={(e) => {
                      m.hide(e.detail === 0);
                      if (to !== move.in) move.onMove(to);
                    }}>
                      <span className="tick">{to === move.in && <Glyph name="ok" />}</span><span className="txt">{f?.name ?? B.unassigned}</span>
                    </button>
                  );
                })}
                <button type="button" className="mi" role="menuitem" tabIndex={-1} onClick={() => {
                  m.hide();
                  move.onNew();
                }}>
                  <span className="tick"><Glyph name="plus" /></span><span className="txt">{B.newFolderMore}</span>
                </button>
              </div>
            )}
          </>}
          {onSettings && <button type="button" className="mi" role="menuitem" tabIndex={-1} onClick={() => {
            m.hide();
            onSettings();
          }}>
            <span className="txt">{B.settings}</span>
          </button>}
        </div>
      )}
    </li>
  );
}

/** Everything between the top row and the bottom bar. `bots` come in list order. `broken`: other refused files, by name;
 *  `failed`: `bot_list` failed; `loading`: it has not answered yet. `found`: a search is
 *  open: the bots whose name or role matches, then `chats`, the app's own rows (with ChatOwner) and notes. `unsafe`: the file
 *  that was refused; the caller passes one row: Default with only its own chats (bots.json), or "All chats" (assign.json, no
 *  one knows whose a chat is). `hidden`: how many chats are in no row: the bot chats Default's row leaves out, or, with no file
 *  refused, chats whose bot isn't in the list. `onFolder`: one change of the folders;
 *  it answers the new list, or throws what Rust refused (nothing is moved until it answers). `closed`: the folders folded
 *  away ("" is Unassigned). The folders are on All only: Unread and a search stay flat. */
export function BotList({ bots, current, tab, maxPins = 3, unsafe, hidden = 0, broken = [], failed = false, loading = false, found, folders = [], closed = [], onFold, onFolder, onTab, onOpen, onPin, onSettings, onRetry }: {
  bots: BotRowData[]; current: string | null; tab: BotTab; maxPins?: number; unsafe?: BotFile; hidden?: number; broken?: string[]; failed?: boolean; loading?: boolean;
  found?: { bots: BotRowData[]; chats: ReactNode };
  folders?: Folder[]; closed?: string[]; onFold?: (folder: string, closed: boolean) => void; onFolder?: (edit: FolderEdit) => Promise<Folder[]>;
  onTab: (tab: BotTab) => void; onOpen: (id: string) => void; onPin: (id: string, pinned: boolean) => void; onSettings?: (id: string) => void; onRetry: () => void;
}) {
  const panel = useId();
  const root = useRef<HTMLDivElement>(null);
  /** The bot just pinned, unpinned or moved: its row goes to another list, and focus goes with it */
  const moved = useRef<{ id: string; pinned?: boolean; folder?: string | null } | null>(null);
  const folderOf = (bot: string) => folders.find((f) => f.bots.includes(bot))?.id ?? null;
  useLayoutEffect(() => {
    const to = moved.current;
    if (!to || !bots.some((b) => b.id === to.id && (to.pinned === undefined ? folderOf(b.id) === to.folder : !!b.pinned === to.pinned))) return;
    moved.current = null;
    const el = [...(root.current?.querySelectorAll<HTMLElement>("[data-bot]") ?? [])].find((e) => e.dataset.bot === to.id);
    if (el && document.activeElement === document.body) return focusWithDeferredRing(el, { preventScroll: false });
  }, [bots, folders]); // eslint-disable-line react-hooks/exhaustive-deps

  /** Try again was pressed (true: by keyboard): its button goes once the bots are read, and the focus goes to a row, never the page */
  const retried = useRef<boolean | null>(null);
  useLayoutEffect(() => {
    const ring = retried.current;
    const el = ring === null || unsafe || failed || broken.length ? null : root.current?.querySelector<HTMLElement>("[data-bot]");
    if (ring === null || !el) return;
    retried.current = null;
    if (document.activeElement === document.body) focusWithDeferredRing(el, { preventScroll: false, showRing: ring });
  });

  /** The name field that is open: a folder's, or a new one's (with the bot that goes into it) */
  const [naming, setNaming] = useState<(Retry & ({ folder: string } | { bot?: string })) | null>(null);
  const [fail, setFail] = useState("");
  const nameNow = (field: NonNullable<typeof naming>) => {
    setFail("");
    setNaming(field);
  };
  /** What gets focus once it is drawn: a folder's header, or New folder */
  const [focusOn, setFocusOn] = useState<string | null>(null);
  useLayoutEffect(() => {
    const el = focusOn === null ? null : root.current?.querySelector<HTMLElement>(focusOn === "" ? ".bot-new" : `[data-folder="${focusOn}"] .bot-fold-btn`);
    if (!el) return;
    setFocusOn(null);
    if (document.activeElement === document.body) focusWithDeferredRing(el, { preventScroll: false });
  }, [focusOn, folders, naming]);
  const change = (edit: Exclude<FolderEdit, { do: "fold" }>, done?: (folders: Folder[]) => void, failed?: () => void) => {
    setFail("");
    onFolder?.(edit).then(done, (e: { kind?: string } | undefined) => {
      moved.current = null;
      const what = edit.do === "move" ? B.folderFail.move(bots.find((b) => b.id === edit.bot)?.name ?? "") : B.folderFail[edit.do];
      setFail([what, B.folderWhy[e?.kind ?? ""]].filter(Boolean).join(" "));
      failed?.();
    });
  };
  const moveBot = (bot: string, folder: string | null) => {
    moved.current = { id: bot, folder };
    onFold?.(folder ?? "", false);
    change({ do: "move", bot, folder });
  };
  const { drag, start } = useBotDrag(root, moveBot);

  const pins = bots.filter((b) => b.pinned);
  const waiting = bots.filter((b) => (b.unread ?? 0) > 0);
  const only = bots.length === 1;
  const layoutOff = broken.includes("layout.json");
  const canFold = !!onFolder && !only && !layoutOff;
  /** `inFolders`: a row of the All tab, which can be moved and dragged */
  const item = (b: BotRowData, tile = false, inFolders = false) => (
    <BotItem key={b.id} bot={b} tile={tile} pinnable={!only && !layoutOff} current={b.id === current} pinsFull={pins.length >= maxPins} maxPins={maxPins} onOpen={() => onOpen(b.id)}
      onSettings={onSettings && unsafe !== "assign.json" ? () => onSettings(b.id) : undefined}
      onPin={(pinned) => {
        moved.current = { id: b.id, pinned };
        onPin(b.id, pinned);
      }}
      {...(inFolders && canFold && !b.gone && {
        source: drag?.bot === b.id,
        onDrag: tile ? undefined : (e: ReactPointerEvent) => start(b.id, folderOf(b.id) ?? "", e),
        move: { folders, in: folderOf(b.id), onMove: (folder: string | null) => moveBot(b.id, folder), onNew: () => nameNow({ bot: b.id }) },
      })} />
  );
  const rest = bots.filter((b) => !b.pinned);
  const loose = rest.filter((b) => folderOf(b.id) === null);
  const grouped = !only && folders.length > 0;
  const group = (folder: Folder | null, rows: BotRowData[]) => {
    const id = folder?.id ?? "";
    return (
      <FolderGroup key={id} folder={folder} count={rows.length} open={!closed.includes(id)} editable={canFold}
        inside={folder ? bots.filter((b) => folder.bots.includes(b.id)).map((b) => b.name) : []}
        drop={!!drag && drag.over === id && drag.from !== id} renaming={naming && "folder" in naming && naming.folder === id ? naming : null}
        onFold={() => onFold?.(id, !closed.includes(id))} onRename={() => nameNow({ folder: id })}
        onNamed={(name, byKey) => {
          setNaming(null);
          if (byKey) setFocusOn(id);
          if (!name) return setFail("");
          change({ do: "rename", folder: id, name }, undefined, () => setNaming((open) => open ?? { folder: id, draft: name, quiet: !byKey }));
        }}
        onDelete={() => change({ do: "delete", folder: id }, () => setFocusOn(""))}>
        {rows.map((b) => item(b, false, true))}
      </FolderGroup>
    );
  };
  const ghost = drag && bots.find((b) => b.id === drag.bot);
  return (
    <div className="bot-list" ref={root} data-dragging={drag ? "true" : undefined}>
      {(unsafe || failed || broken.length > 0) && <div className="bot-unsafe" role="alert">
        {unsafe && <p>{B.unsafe} {B.unsafeFile(unsafe)}{hidden > 0 && ` ${B.hidden(hidden)}`}</p>}
        {failed && <p>{B.listFailed}</p>}
        {broken.map((f) => <p key={f}>{B.broken[f]}</p>)}
        <button type="button" className="act quiet" onClick={(e) => { retried.current = e.detail === 0; onRetry(); }}>{B.retry}</button>
      </div>}
      {found ? <>
        {found.bots.length > 0 && <section aria-label={B.list}><h3 className="group label">{B.list}</h3><ul>{found.bots.map((b) => item(b))}</ul></section>}
        {found.chats}
      </> : <>
        {!only && <BotTabs tab={tab} unread={waiting.length} panel={panel} onTab={onTab} />}
        <div id={panel} {...(!only && { role: "tabpanel", "aria-label": B[tab] })}>
          {only || tab === "all" ? <>
            {pins.length > 0 && <ul className="bot-pins">{pins.map((b) => item(b, true, true))}</ul>}
            {grouped ? <>
              {folders.map((f) => group(f, rest.filter((b) => f.bots.includes(b.id))))}
              {(loose.length > 0 || drag) && group(null, loose)}
            </> : <ul>{rest.map((b) => item(b, false, true))}</ul>}
            {canFold && (naming && !("folder" in naming)
              ? <NameField draft={naming.draft} quiet={naming.quiet} onNamed={(name, byKey) => {
                const bot = naming.bot;
                setNaming(null);
                if (!name) {
                  if (byKey) setFocusOn("");
                  return setFail("");
                }
                change({ do: "new", name, ...(bot && { bot }) }, (made) => byKey && setFocusOn(made[made.length - 1]?.id ?? ""),
                  () => setNaming((open) => open ?? { bot, draft: name, quiet: !byKey }));
              }} />
              : <button type="button" className="bot-new" onClick={() => nameNow({})}><Glyph name="plus" />{B.newFolder}</button>)}
            {only && !loading && !unsafe && !failed && <div className="bot-first"><b>{B.first.title}</b>{B.first.body}</div>}
            {!unsafe && hidden > 0 && <p className="bot-orphans">{B.orphans(hidden)}</p>}
          </> : waiting.length > 0 ? <ul>{waiting.map((b) => item(b))}</ul>
            : <div className="bot-none"><b>{B.noneUnread.title}</b>{B.noneUnread.body}</div>}
        </div>
      </>}
      {fail && <p className="bot-fail" role="alert">{fail}</p>}
      {ghost && <div className="bot-ghost" aria-hidden="true" style={{ left: drag.x + 8, top: drag.y + 24, translate: `min(0px, calc(100vw - 100% - ${drag.x + 16}px)) 0` }}><BotAvatar role={ghost.role} colour={ghost.colour} size={24} /><b>{ghost.name}</b></div>}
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
  bot: Pick<BotRowData, "name" | "role" | "colour" | "needs" | "working">; onBack?: () => void;
} & Omit<Parameters<typeof ChatsPanel>[0], "bot">) => (
  <>
    {onBack && <BackButton onBack={onBack} />}
    <span className="bot-who"><BotAvatar role={bot.role} colour={bot.colour} size={24} needs={bot.needs} working={bot.working} /><b>{bot.name}</b>{bot.role && <span className="bot-tag">{bot.role}</span>}</span>
    <ChatsPanel bot={bot.name} {...panel} />
  </>
);

export const BackButton = ({ onBack }: { onBack: () => void }) => (
  <button type="button" className="icon bot-back" aria-label={B.back} title={B.back} onClick={onBack}><Chevron to="right" /></button>
);

/** One line above the text box: the folder was skipped, or the model in use is not the bot's. Text from B.folderSkipped / B.modelDiffers. */
export const BotNote = ({ text }: { text: string }) => <p className="bot-note" role="status">{text}</p>;
