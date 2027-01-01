import { useEffect, useId, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { MORE_ICON } from "../../ui/Copy.tsx";
import { EngineIcon } from "../../ui/icons.tsx";
import { type Api, type ChatRow, type ErrorPayload } from "../chat/chat.ts";
import { T } from "../../copy/strings.ts";
import { baseName, type FolderList } from "../folder/folder.ts";
import { focusWithDeferredRing } from "../../ui/focus.ts";
import { shownTitle } from "./search.ts";

const words = T.manage;
const MAX_ARCHIVE_PAGES = 100;
export type EditChat = { kind: "rename"; name: string } | { kind: "archive" | "unarchive" | "delete" };

export async function archivedChats(api: Api): Promise<{ rows: ChatRow[]; partial: boolean }> {
  const folders = api.invoke<FolderList>("chat_folders", { archived: true }).catch((error: ErrorPayload) => ({
    chats: [],
    partial: error?.kind !== "unsafe",
  }));
  const rows = new Map<string, ChatRow>();
  const seen = new Set<string>();
  let cursor: string | null = null;
  let partial = false;
  try {
    for (let attempt = 0; attempt < MAX_ARCHIVE_PAGES; attempt++) {
      const page: { chats: ChatRow[]; next: string | null } = await api.invoke("chat_list", { archived: true, ...(cursor ? { cursor } : {}) });
      for (const row of page.chats) rows.set(row.chat, row);
      cursor = page.next;
      if (cursor === null || seen.has(cursor)) break;
      seen.add(cursor);
    }
  } catch {
    partial = true;
  }
  const folderRows = await folders;
  for (const row of folderRows.chats) rows.set(row.chat, row);
  return { rows: [...rows.values()].sort((a, b) => b.updatedAt - a.updatedAt), partial: partial || cursor !== null || folderRows.partial };
}

type Mode = "menu" | "rename" | "confirm" | null;
type Failure = { action: EditChat; reason: string };

export function ManagedChatRow({ row, claude = false, now = false, archived, selected, busy, end, open, edit }: {
  row: ChatRow;
  /** True for Claude chats (shown via the engine icon and label) */
  claude?: boolean;
  /** S18 L4: the chat moved to Claude after it began on Codex: the row shows both logos */
  now?: boolean;
  archived: boolean;
  selected: boolean;
  busy: boolean;
  end: ReactNode;
  open: () => void;
  edit: (action: EditChat) => Promise<void>;
}) {
  const id = useId();
  const title = shownTitle(row);
  const [mode, setMode] = useState<Mode>(null);
  const [name, setName] = useState("");
  const [pending, setPending] = useState(false);
  const [failure, setFailure] = useState<Failure | null>(null);
  const root = useRef<HTMLLIElement>(null);
  const main = useRef<HTMLButtonElement>(null);
  const more = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const cancel = useRef<HTMLButtonElement>(null);
  const confirm = useRef<HTMLButtonElement>(null);
  const dialog = useRef<HTMLDivElement>(null);
  const inputActive = useRef(false);
  const applying = useRef(false);
  const restore = useRef<{ target: "row" | "more"; showRing: boolean } | null>(null);

  useLayoutEffect(() => {
    if (mode === "menu") menu.current?.querySelector<HTMLElement>("button:not(:disabled)")?.focus();
    else if (mode === "rename") {
      input.current?.focus();
      input.current?.select();
    } else if (mode === "confirm" && cancel.current) {
      dialog.current?.scrollIntoView({ block: "nearest" });
      return focusWithDeferredRing(cancel.current);
    }
    else if (restore.current) {
      const { target, showRing } = restore.current;
      restore.current = null;
      const button = (target === "row" ? main : more).current;
      if (button) return focusWithDeferredRing(button, { preventScroll: false, showRing });
    }
  }, [mode]);

  useEffect(() => {
    if (mode !== "menu" && mode !== "confirm") return;
    const outside = (event: PointerEvent) => {
      if (!(event.target instanceof Node) || root.current?.contains(event.target)) return;
      const button = (mode === "menu" ? more : main).current;
      setMode(null);
      // Let the pointer give focus to its target first. Blank space leaves focus on the body.
      requestAnimationFrame(() => {
        if (button?.isConnected && document.activeElement === document.body) focusWithDeferredRing(button);
      });
    };
    document.addEventListener("pointerdown", outside);
    return () => document.removeEventListener("pointerdown", outside);
  }, [mode]);

  const close = (target: "row" | "more" | null, showRing = false) => {
    inputActive.current = false;
    restore.current = target ? { target, showRing } : null;
    setMode(null);
  };
  const rename = (initial = row.title) => {
    setName(initial);
    inputActive.current = true;
    setMode("rename");
  };
  const submit = async (action: EditChat) => {
    if (applying.current) return;
    applying.current = true;
    setPending(true);
    setFailure(null);
    try {
      await edit(action);
    } catch (error) {
      const kind = (error as ErrorPayload | null)?.kind;
      const reason = kind === "busy" ? words.busy : kind === "bad_title" ? words.badTitle
        : kind === "not_ours" || kind === "missing" ? words.unavailable
        : kind === "record_update" ? words.recordUpdate
        : claude ? words.claudeAgain(action.kind) : words.wait;
      setFailure({ action, reason });
    } finally {
      applying.current = false;
      setPending(false);
    }
  };
  const finishName = (focus: boolean) => {
    if (!inputActive.current) return;
    close(focus ? "row" : null, focus);
    const value = name.trim();
    if (value && value !== row.title) void submit({ kind: "rename", name: value });
  };
  const shortcut = (e: KeyboardEvent<HTMLButtonElement>) => {
    if (e.nativeEvent.isComposing || pending) return;
    const context = e.key === "ContextMenu" || (e.key === "F10" && e.shiftKey);
    const remove = e.key === "Backspace" && e.metaKey && !e.shiftKey && !e.altKey && !e.ctrlKey;
    const change = !archived && e.key === "F2" && !e.shiftKey && !e.altKey && !e.metaKey && !e.ctrlKey;
    if (!context && !remove && !change) return;
    e.preventDefault();
    e.stopPropagation();
    if (context) setMode("menu");
    else if (change) rename();
    else setMode("confirm");
  };
  const menuKey = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      close("more", true);
    } else if (["ArrowUp", "ArrowDown", "Home", "End"].includes(e.key)) {
      e.preventDefault();
      const items = [...e.currentTarget.querySelectorAll<HTMLButtonElement>("button:not(:disabled)")];
      if (!items.length) return;
      const at = items.indexOf(document.activeElement as HTMLButtonElement);
      const next = e.key === "Home" ? 0 : e.key === "End" ? items.length - 1
        : (at + (e.key === "ArrowUp" ? -1 : 1) + items.length) % items.length;
      items[next].focus();
    }
  };
  const confirmKey = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key === "Escape" || (e.key === "Enter" && e.target === cancel.current)) {
      e.preventDefault();
      e.stopPropagation();
      close("row", true);
    } else if (e.key === "Tab") {
      e.preventDefault();
      (e.target === cancel.current && !busy ? confirm : cancel).current?.focus();
    }
  };
  const finish = (kind: "archive" | "unarchive" | "delete", showRing: boolean) => {
    close("row", showRing);
    void submit({ kind });
  };

  return (
    <li ref={root} data-managed-chat={row.chat} aria-busy={pending || undefined} onContextMenu={(e) => {
      if (mode === "confirm" || mode === "rename" || pending) return;
      e.preventDefault();
      setMode("menu");
    }}>
      {mode === "rename" ? <>
        <input ref={input} className="rename" data-chat-action aria-label={words.name} value={name}
          onChange={(e) => setName(e.target.value)} onBlur={() => finishName(false)} onKeyDown={(e) => {
            if (e.nativeEvent.isComposing || (e.key !== "Enter" && e.key !== "Escape")) return;
            e.preventDefault();
            e.stopPropagation();
            if (e.key === "Escape") close("row", true);
            else finishName(true);
          }} />
        <p className="rename-hint">{words.renameHint}</p>
      </> : <>
        <button type="button" ref={main} className="row" aria-current={selected ? "true" : undefined} onKeyDown={shortcut}
          onClick={() => {
            if (!pending && mode !== "confirm") {
              if (archived) setMode("menu");
              else open();
            }
          }}>
          <EngineIcon engine={claude ? "claude" : "codex"} name={claude ? T.engine.claude : T.engine.codex} />
          {now && !claude && <EngineIcon engine="claude" name={T.engine.claude} />}
          <span className="title">{title}</span>{end}
        </button>
        <button type="button" ref={more} className="ib row-more" aria-label={words.more(title)} aria-haspopup="menu"
          aria-expanded={mode === "menu"} disabled={pending} onKeyDown={shortcut} onClick={(e) => mode === "menu" ? close("more", e.detail === 0) : setMode("menu")}>
          {MORE_ICON}
        </button>
      </>}
      {mode === "menu" && (
        <div ref={menu} className="menu row-menu" data-chat-action role="menu" onKeyDown={menuKey}
          onBlur={(e) => { if (e.relatedTarget && !root.current?.contains(e.relatedTarget)) close(null); }}>
          {!archived && <button type="button" className="mi" role="menuitem" onClick={() => rename()}>{words.rename}<span className="key">F2</span></button>}
          <button type="button" className="mi" role="menuitem" disabled={busy} title={busy ? words.busy : undefined}
            onClick={(e) => finish(archived ? "unarchive" : "archive", e.detail === 0)}>{archived ? words.unarchive : words.archive}</button>
          <hr role="separator" />
          <button type="button" className="mi bad" role="menuitem" disabled={busy} title={busy ? words.busy : undefined}
            onClick={() => setMode("confirm")}>{words.deleteMenu}<span className="key">⌘⌫</span></button>
        </div>
      )}
      {mode === "confirm" && (
        <div ref={dialog} className="menu row-menu confirm" data-chat-action role="alertdialog" aria-modal="true"
          aria-labelledby={id} aria-describedby={`${id}-delete-note`} onKeyDown={confirmKey}>
          <h4 id={id}>{words.confirm(title)}</h4>
          <p id={`${id}-delete-note`}>{busy ? words.busy : <>{words.permanent}{!archived && ` ${words.archiveInstead}`}{claude && row.folder && ` ${words.keepFiles(baseName(row.folder))}`}</>}</p>
          <div className="btns">
            <button type="button" className="act quiet" ref={cancel} onClick={(e) => close("row", e.detail === 0)}>{words.cancel}</button>
            <button type="button" className="act danger" ref={confirm} disabled={busy} onClick={(e) => finish("delete", e.detail === 0)}>{words.delete}</button>
          </div>
        </div>
      )}
      {failure && (
        <div className="row-err" role="alert">
          <p>{failure.reason === words.recordUpdate || failure.reason === words.claudeAgain(failure.action.kind) ? failure.reason : words.couldNot(failure.action.kind, failure.reason)}</p>
          {failure.reason !== words.recordUpdate && <button type="button" className="act" onClick={() => {
            if (failure.action.kind === "rename") rename(failure.action.name);
            else if (failure.action.kind === "delete") setMode("confirm");
            else void submit(failure.action);
          }}>{T.error.retry}</button>}
        </div>
      )}
    </li>
  );
}
