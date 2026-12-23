// S10 mock A: the folder chip above the text box. In a new chat it is a button with a menu (the last folder, Choose
// folder…, No folder); once the chat has a message it is plain text (the folder belongs to the chat). A refused
// folder says why on the line next to it.
// Split with UX/UI: props, ARIA, labels, order, keys and data-* are the logic's; the look and `.ico` are UX/UI's.
import { useEffect, useRef, useState } from "react";
import { T } from "../../copy/strings.ts";
import { baseName, tilde } from "./folder.ts";
import { Chevron, Glyph } from "../../ui/icons.tsx";

export type FolderPick = { path: string } | "choose" | "own" | null;
/** S35: Default's own folder, offered in a chat with no message yet. `checked`: the chat will use it (it has no
 *  folder until then); `path`: once it is made */
export type OwnRow = { path: string | null; checked: boolean };

export function FolderChip({ folder, known, fixed, busy, error, onPick, onMemory, after, provider = "Codex", note = T.folder.lastUsed, own = null, home = null }: {
  /** S35: the bot's own folder, once made */
  own?: string | null;
  home?: OwnRow | null;
  /** S17: whose chat it is, for the menu label */
  provider?: string;
  /** The chat's folder (real path); null: text only */
  folder: string | null;
  /** S33: what the offered folder is, after its path (a bot's chat: B.botFolder) */
  note?: string;
  /** The folder the menu offers ("last used"): the chat's, or the one it had before No folder */
  known: string | null;
  /** The chat has a message: the folder can't change */
  fixed: boolean;
  /** A change is being made: the chip waits */
  busy: boolean;
  /** Why the last pick was refused */
  error: string | null;
  onPick: (pick: FolderPick) => void;
  onMemory?: (folder: string) => void;
  /** S10 PR 4: what follows the chip on its row (the MCP servers chip) */
  after?: React.ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const chip = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const F = T.folder;

  useEffect(() => {
    if (!open) return;
    menu.current?.querySelector<HTMLElement>("[role^=menuitem]")?.focus();
    const away = (e: PointerEvent) => {
      if (!menu.current?.contains(e.target as Node) && !chip.current?.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("pointerdown", away);
    return () => document.removeEventListener("pointerdown", away);
  }, [open]);
  useEffect(() => {
    if (fixed || busy) setOpen(false);
  }, [fixed, busy]);

  if (fixed) {
    if (folder === null) return null; // a text-only chat: as before S10
    return (
      <div className="folder-row" data-testid="folder-row">
        <span className="folder fixed" title={tilde(folder)}>
          <Glyph name="folder" />
          <span className="name">{baseName(folder)}</span>
        </span>
        {after}
      </div>
    );
  }

  const pick = (p: FolderPick) => {
    setOpen(false);
    chip.current?.focus();
    onPick(p);
  };
  const onMenuKey = (e: React.KeyboardEvent) => {
    const items = [...(menu.current?.querySelectorAll<HTMLElement>("[role^=menuitem]") ?? [])];
    const at = items.indexOf(document.activeElement as HTMLElement);
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation(); // closes the menu only (not Stop, not Decline)
      setOpen(false);
      chip.current?.focus();
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const step = e.key === "ArrowDown" ? 1 : -1;
      items[(at + step + items.length) % items.length]?.focus();
    } else if (e.key === "Home" || e.key === "End") {
      e.preventDefault();
      items[e.key === "Home" ? 0 : items.length - 1]?.focus();
    } else if (e.key === "Tab") setOpen(false);
  };
  const on = folder !== null;
  // Default's own folder has its own row (`home`), never a second one here
  const offered = home && (known ?? folder) === home.path ? null : known ?? folder;
  /** The chat will use Default's own folder, not made or not yet in it */
  const waits = !on && !!home?.checked;
  const homeName = home?.path ? baseName(home.path) : F.own.chip;
  const memoryOf = folder ?? (waits ? home!.path : null);
  return (
    <div className="folder-row" data-testid="folder-row">
      <button
        ref={chip}
        className="folder"
        type="button"
        aria-haspopup="menu"
        aria-expanded={open}
        title={waits ? home!.path ? F.chip(tilde(home!.path)) : F.own.title : F.chip(folder && tilde(folder))}
        disabled={busy}
        data-busy={busy || undefined}
        onClick={() => setOpen((o) => !o)}
      >
        {(on || waits) && <Glyph name="folder" />}
        <span className="name">{on ? baseName(folder) : waits ? homeName : F.none}</span>
        <Chevron to="down" />
      </button>
      {after}
      {open && (
        <div ref={menu} className="menu wide up" role="menu" aria-label={F.menu} onKeyDown={onMenuKey}>
          <div className="menu-label" aria-hidden="true">{F.menuLabel(provider)}</div>
          {home && (
            <button className="mi two" type="button" role="menuitemradio" aria-checked={waits || (on && folder === home.path)} tabIndex={-1} onClick={() => pick("own")}>
              <Glyph name="folder" />
              <span className="txt">
                {homeName}
                <small>{home.path ? `${tilde(home.path)} · ${F.own.note}` : F.own.sub}</small>
              </span>
              {(waits || (on && folder === home.path)) && <span className="ck"><Glyph name="ok" /></span>}
            </button>
          )}
          {offered !== null && (
            <button className="mi two" type="button" role="menuitemradio" aria-checked={on && folder === offered} tabIndex={-1} onClick={() => pick({ path: offered })}>
              <Glyph name="folder" />
              <span className="txt">
                {baseName(offered)}
                <small>{tilde(offered)} · {offered === own ? F.own.note : note}</small>
              </span>
              {on && folder === offered && <span className="ck"><Glyph name="ok" /></span>}
            </button>
          )}
          <button className="mi" type="button" role="menuitem" tabIndex={-1} onClick={() => pick("choose")}>{F.choose}</button>
          <hr />
          <button className="mi two" type="button" role="menuitemradio" aria-checked={!on && !waits} tabIndex={-1} onClick={() => pick(null)}>
            <span className="txt">
              {F.none}
              <small>{F.noneNote}</small>
            </span>
            {!on && !waits && <span className="ck"><Glyph name="ok" /></span>}
          </button>
          {memoryOf !== null && onMemory && <>
            <hr />
            <button className="mi" type="button" role="menuitem" tabIndex={-1} onClick={() => {
              setOpen(false);
              onMemory(memoryOf);
            }}>{memoryOf === own || memoryOf === home?.path ? F.own.memory : `Memory for ${baseName(memoryOf)}…`}</button>
          </>}
        </div>
      )}
      {error && <p className="folder-err" role="alert">{error}</p>}
    </div>
  );
}
