// The bots sidebar's menus and long press (S33). No IPC here.
import { type Dispatch, type KeyboardEvent, type MouseEvent, type PointerEvent as ReactPointerEvent, type RefObject, type SetStateAction, useEffect, useLayoutEffect, useRef, useState } from "react";
import { focusWithDeferredRing } from "../../ui/focus.ts";

/** One open menu (or panel, whose `items` are its rows): focus goes in, arrows, Home and End move, Esc or a press outside closes, focus returns to what opened it */
/** `control`: the app holds whether it is open (it stays open across a change of pane); `opener`: who gets focus back
 *  when it was not opened by a press */
export function useMenu(sel = "[role^=menuitem]", control?: [boolean, Dispatch<SetStateAction<boolean>>], opener?: RefObject<HTMLElement | null>) {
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

const LONG_PRESS_MS = 500;

/** A menu also opens by right-click, the menu key and, without a mouse, a long press. `opens` false: none of them.
 *  `ate`: this click ends a long press, so it does nothing. */
export function usePress(open: () => void, opens = true) {
  const press = useRef({ timer: 0, fired: false });
  useEffect(() => () => clearTimeout(press.current.timer), []);
  const end = () => clearTimeout(press.current.timer);
  return {
    ate: () => {
      const fired = press.current.fired;
      press.current.fired = false;
      return fired;
    },
    context: (e: MouseEvent) => {
      if (!opens) return;
      e.preventDefault();
      end();
      open();
    },
    on: {
      onKeyDown: (e: KeyboardEvent) => {
        if (!opens || (e.key !== "ContextMenu" && !(e.key === "F10" && e.shiftKey))) return;
        e.preventDefault();
        open();
      },
      onPointerDown: (e: ReactPointerEvent) => {
        press.current.fired = false;
        if (!opens || e.pointerType === "mouse") return;
        press.current.timer = window.setTimeout(() => {
          press.current.fired = true;
          open();
        }, LONG_PRESS_MS);
      },
      onPointerUp: end, onPointerCancel: end, onPointerLeave: end,
    },
  };
}
