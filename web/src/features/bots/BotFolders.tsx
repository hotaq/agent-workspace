// The sidebar's folders (S33 PR 7, direction D2): a folder's header with its menu, the name typed in place, and dragging a
// bot onto a folder. No IPC here: the window asks.
import { type PointerEvent as ReactPointerEvent, type ReactNode, type RefObject, useEffect, useLayoutEffect, useRef, useState } from "react";
import { B } from "../../copy/bots.ts";
import { Chevron, Glyph } from "../../ui/icons.tsx";
import { useMenu, usePress } from "./useMenu.ts";

/** One folder of `bot_list`, as `layout.json` keeps it */
export type Folder = { id: string; name: string; bots: string[]; closed?: boolean };
/** What `bot_folder` takes. `bot` of new: it moves into the new folder. `folder` null: out of every folder */
export type FolderEdit =
  | { do: "new"; name: string; bot?: string }
  | { do: "rename"; folder: string; name: string }
  | { do: "delete"; folder: string }
  | { do: "move"; bot: string; folder: string | null }
  | { do: "fold"; folder: string; closed: boolean };

/** A name whose save failed, to type again: `quiet` comes back without taking focus (the owner had clicked away) */
export type Retry = { draft?: string; quiet?: boolean };

/** The name, typed in place: Enter or leaving saves, Esc cancels. `onNamed(null)`: nothing to save. */
export function NameField({ name = "", draft, quiet = false, onNamed }: Retry & { name?: string; onNamed: (name: string | null, byKey: boolean) => void }) {
  const [value, setValue] = useState(draft ?? name);
  const input = useRef<HTMLInputElement>(null);
  const done = useRef(false);
  useLayoutEffect(() => {
    if (quiet) return; // taking focus back would save again on the next click away, and fail again
    input.current?.focus();
    input.current?.select();
    input.current?.scrollIntoView?.({ block: "nearest" });
  }, []);
  const finish = (save: boolean, byKey: boolean) => {
    if (done.current) return;
    done.current = true;
    const to = value.trim();
    onNamed(save && to && to !== name ? to : null, byKey);
  };
  return (
    <div className="bot-name" data-chat-action>
      <label><Glyph name="folder" /><input ref={input} aria-label={B.folderName} maxLength={40} value={value} autoComplete="off" spellCheck={false}
        onChange={(e) => setValue(e.target.value)} onBlur={() => finish(true, false)}
        onKeyDown={(e) => {
          if (e.nativeEvent.isComposing || e.keyCode === 229 || (e.key !== "Enter" && e.key !== "Escape")) return;
          e.preventDefault(); // Esc closes the field only, never stops a turn
          e.stopPropagation();
          finish(e.key === "Enter", true);
        }} /></label>
      <p>{B.folderKeys}</p>
    </div>
  );
}

/** A folder and its bots; `folder` null is Unassigned, which has no menu. `inside`: the names of all its bots. */
export function FolderGroup({ folder, count, open, editable, inside, drop, renaming, onFold, onRename, onNamed, onDelete, children }: {
  folder: Folder | null; count: number; open: boolean; editable: boolean; inside: string[]; drop: boolean; renaming: Retry | null;
  onFold: () => void; onRename: () => void; onNamed: (name: string | null, byKey: boolean) => void; onDelete: () => void; children: ReactNode;
}) {
  const name = folder?.name ?? B.unassigned;
  const can = editable && !!folder;
  const head = useRef<HTMLButtonElement>(null);
  const m = useMenu();
  const press = usePress(() => m.show(head.current), can);
  const [asking, setAsking] = useState(false);
  const cancel = useRef<HTMLButtonElement>(null);
  const ask = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!asking) return;
    const outside = (e: PointerEvent) => {
      if (e.target instanceof Node && !ask.current?.contains(e.target)) setAsking(false);
    };
    document.addEventListener("pointerdown", outside);
    return () => document.removeEventListener("pointerdown", outside);
  }, [asking]);
  useLayoutEffect(() => {
    if (!asking) return;
    cancel.current?.focus();
    cancel.current?.parentElement?.parentElement?.scrollIntoView?.({ block: "nearest" });
  }, [asking]);
  const keep = () => {
    setAsking(false);
    head.current?.focus();
  };
  return (
    <section className="bot-group" aria-label={name} data-folder={folder?.id ?? ""} data-drop={drop || undefined}>
      {renaming ? <NameField name={name} {...renaming} onNamed={onNamed} /> : (
        <div className="bot-fold" data-open={m.open || asking || undefined} onContextMenu={press.context}>
          <button ref={head} type="button" className="bot-fold-btn" aria-expanded={open} {...press.on} onClick={() => {
            if (!press.ate()) onFold();
          }}>
            <Chevron to="right" />{folder && <Glyph name="folder" />}<span className="nm">{name}</span>
            {drop ? <span className="to" aria-hidden="true">{B.moveHere(name)}</span> : <span className="c">{count}</span>}
          </button>
          {can && (
            <button type="button" className="icon bot-more" aria-label={B.moreFolder(name)} title={B.moreFolder(name)} aria-haspopup="menu" aria-expanded={m.open}
              onClick={(e) => (m.open ? m.hide(e.detail === 0) : m.show(e.currentTarget))}><Glyph name="more" /></button>
          )}
          {m.open && (
            <div ref={m.menu} className="menu bot-menu" data-chat-action role="menu" aria-label={name} onKeyDown={m.onKeyDown}>
              <button type="button" className="mi" role="menuitem" tabIndex={-1} onClick={() => {
                m.hide();
                onRename();
              }}><span className="txt">{B.rename}</span></button>
              <button type="button" className="mi danger" role="menuitem" tabIndex={-1} onClick={() => {
                m.hide();
                setAsking(true);
              }}><span className="txt">{B.deleteFolder}</span></button>
            </div>
          )}
          {asking && (
            <div ref={ask} className="bot-ask" data-chat-action role="alertdialog" aria-label={B.deleteAsk(name)} onKeyDown={(e) => {
              if (e.key !== "Escape") return;
              e.preventDefault();
              e.stopPropagation();
              keep();
            }}>
              <b>{B.deleteAsk(name)}</b>
              <p>{B.deleteNote(inside)}</p>
              <div>
                <button type="button" ref={cancel} className="act quiet" onClick={keep}>{B.cancel}</button>
                <button type="button" className="act danger" onClick={() => {
                  setAsking(false);
                  onDelete();
                }}>{B.deleteFolder}</button>
              </div>
            </div>
          )}
        </div>
      )}
      {open && <ul>{children}</ul>}
    </section>
  );
}

/** How far the mouse goes before a press is a drag, in px */
const SLOP = 5;
/** The list scrolls by itself while the pointer is this near its top or bottom (px), this fast (px a ms: 8 px a frame at
 *  60 Hz). By the clock, not by the frame, so a slow or a 120 Hz screen scrolls as fast; a late frame counts for at most
 *  LATE ms, so the list never jumps after a stall */
const EDGE = 32, SPEED = .48, LATE = 100;

/** Drag a bot's row onto a folder, with a mouse; touch and keyboard have "Move to folder". Pointer events, not HTML5 drag:
 *  Thoth's window keeps `dragover` and `drop` for its own file drop, so the page never gets them there. `from` and `over`
 *  are folder ids, "" for Unassigned. */
export function useBotDrag(root: RefObject<HTMLElement | null>, onDrop: (bot: string, folder: string | null) => void) {
  const [drag, setDrag] = useState<{ bot: string; from: string; over?: string; x: number; y: number } | null>(null);
  const stop = useRef(() => {});
  useEffect(() => () => stop.current(), []);
  const drop = useRef(onDrop);
  drop.current = onDrop;
  const start = (bot: string, from: string, down: ReactPointerEvent) => {
    if (down.pointerType !== "mouse" || down.button !== 0) return;
    stop.current();
    const { clientX, clientY } = down;
    let over: string | undefined;
    let moving = false;
    let cancelled = false;
    const box = root.current?.closest("nav");
    let x = 0, y = 0, by = 0, frame = 0, last = 0, rest = 0; // by: up, down or neither
    const aim = (at: EventTarget | null) => {
      const group = at instanceof Element ? at.closest<HTMLElement>("[data-folder]") : null;
      over = group && root.current?.contains(group) ? group.dataset.folder : undefined;
      setDrag({ bot, from, over, x, y });
    };
    const roll = (now: number) => {
      frame = 0;
      if (!box || !by) return;
      // whole pixels only (a fraction of scrollTop can be lost); what is left over waits for the next frame
      rest += (last ? Math.min(now - last, LATE) : 1000 / 60) * SPEED; // the first frame counts as 1/60 s
      last = now;
      const px = Math.floor(rest);
      rest -= px;
      box.scrollTop += by * px;
      // only the edge itself ends it, never a frame that moved nothing: the pointer is still, so nothing would start it again.
      // 1 px of slack at the bottom: scrollTop can be a fraction where the two heights are whole numbers
      if (by < 0 ? box.scrollTop > 0 : box.scrollTop <= box.scrollHeight - box.clientHeight - 1) frame = requestAnimationFrame(roll);
    };
    // what is under a still pointer changes as the list scrolls
    const scrolled = () => {
      if (moving && !cancelled) aim(document.elementFromPoint(x, y));
    };
    const move = (e: PointerEvent) => {
      if (e.buttons === 0) return stop.current(); // the button came up where no pointerup reached the page
      if (cancelled || (!moving && Math.hypot(e.clientX - clientX, e.clientY - clientY) < SLOP)) return;
      moving = true;
      ({ clientX: x, clientY: y } = e);
      aim(e.target);
      if (!box) return;
      // the edges are those of what can be seen: the list's own top and bottom rows cover them (its scroll-padding)
      const r = box.getBoundingClientRect(), pad = getComputedStyle(box);
      by = x < r.left || x > r.right ? 0
        : y < r.top + (parseFloat(pad.scrollPaddingTop) || 0) + EDGE ? -1
        : y > r.bottom - (parseFloat(pad.scrollPaddingBottom) || 0) - EDGE ? 1 : 0;
      if (by && !frame) {
        last = rest = 0;
        frame = requestAnimationFrame(roll);
      }
    };
    const up = () => {
      stop.current();
      if (!moving) return;
      // the click that ends a drag opens nothing
      const eat = (e: Event) => e.stopPropagation();
      window.addEventListener("click", eat, true);
      setTimeout(() => window.removeEventListener("click", eat, true));
      if (!cancelled && over !== undefined && over !== from) drop.current(bot, over || null);
    };
    const key = (e: globalThis.KeyboardEvent) => {
      if (e.key !== "Escape" || !moving) return;
      e.preventDefault(); // Esc ends the drag only, never stops a turn
      e.stopPropagation();
      cancelled = true; // the listeners stay until the button is let go, to take its click
      by = 0;
      setDrag(null);
    };
    stop.current = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", stop.current);
      window.removeEventListener("keydown", key, true);
      box?.removeEventListener("scroll", scrolled);
      cancelAnimationFrame(frame);
      by = 0;
      setDrag(null);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", stop.current);
    window.addEventListener("keydown", key, true);
    box?.addEventListener("scroll", scrolled);
  };
  return { drag, start };
}
