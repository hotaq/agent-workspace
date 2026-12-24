// S34: the Links page (docs/stories/S34-links.md), a lazy chunk. The look is LinksLook.tsx; reading the memories and
// notes, and the run, are LinksScreen.tsx.
import { type ReactNode, useEffect, useRef } from "react";
import { DRAG } from "../../app/titlebar.ts";
import { L } from "../../copy/links.ts";
import { T } from "../../copy/strings.ts";
import { Mark } from "../../ui/Brand.tsx";
import { focusWithDeferredRing } from "../../ui/focus.ts";
import { LinksLook, type LinksLookProps } from "./LinksLook.tsx";

const CloseIcon = <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M5 5l8 8M13 5l-8 8" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" /></svg>;

export function LinksPage({ toolbar, behind, narrow, onClose, ...look }: LinksLookProps & { toolbar?: ReactNode; behind: boolean; narrow: boolean; onClose: (showRing: boolean) => void }) {
  const root = useRef<HTMLElement>(null);
  useEffect(() => {
    // narrow: the toolbar's Back is the way out, so there is no second button that does the same
    const first = root.current?.querySelector<HTMLElement>("header button");
    if (first) return focusWithDeferredRing(first);
  }, []);
  // the focus can end on nothing (a button that was pressed goes away or goes off, a click on blank space): Escape still leaves
  useEffect(() => {
    if (behind) return;
    const esc = (e: KeyboardEvent) => { if (e.key === "Escape" && !e.isComposing && e.target === document.body) onClose(true); };
    document.addEventListener("keydown", esc);
    return () => document.removeEventListener("keydown", esc);
  }, [behind, onClose]);
  return (
    <section ref={root} className="pane links" inert={behind || undefined} aria-label={L.page} onKeyDown={(e) => {
      if (e.key !== "Escape" || e.nativeEvent.isComposing) return;
      e.stopPropagation();
      onClose(true);
    }}>
      <header {...DRAG}>{toolbar}<h1><Mark />{T.app}</h1><span className="chat-name">{L.page}</span>
        {!narrow && <button type="button" className="icon lk-close" aria-label={L.close} onClick={(e) => onClose(e.detail === 0)}>{CloseIcon}</button>}
      </header>
      <main><LinksLook {...look} /></main>
    </section>
  );
}
