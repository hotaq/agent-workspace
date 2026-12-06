// Copy icons (owner, S9: icons instead of the "Copy" text button; design/S9 system, UX/UI):
// - under a finished answer: the reply actions, one ⋯ (a menu with Copy text and Copy as Markdown; owner: ⋯ only,
//   more items later)
// - on each code block: one copy icon (T.codeCopy)
// Only what works today has a button. Class names are the ones UX/UI's system B styles (.acts, .ib, .tip, .menu, .mi);
// the look is UX/UI's PR.
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { copyText } from "../features/chat/chat.ts";
import { T } from "../copy/strings.ts";

/** How long a copy icon shows ✓ (or ×) and its tip after a press */
export const COPY_MS = 1500;
/** The room between ⋯ and its menu (app.css .menu: 4 px), counted when deciding to open it upward */
const MENU_GAP = 4;

type Result = "idle" | "done" | "failed";

/** A mouse press never takes focus: the text box keeps it (WebKit focuses nothing; this makes it the same everywhere) */
const keepFocus = (e: React.MouseEvent) => e.preventDefault();

const COPY_ICON = (
  <svg viewBox="0 0 16 16" aria-hidden="true">
    <rect x="5.5" y="5.5" width="8" height="8" rx="1.5" fill="none" stroke="currentColor" strokeWidth="1.4" />
    <path d="M10.5 3.5v-.5A1.5 1.5 0 0 0 9 1.5H4A1.5 1.5 0 0 0 2.5 3v5A1.5 1.5 0 0 0 4 9.5h.5" fill="none" stroke="currentColor" strokeWidth="1.4" />
  </svg>
);
const DONE_ICON = <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3 8.5l3.2 3.2L13 4.8" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" /></svg>;
const FAILED_ICON = <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4.5 4.5l7 7M11.5 4.5l-7 7" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" /></svg>;
export const MORE_ICON = (
  <svg viewBox="0 0 16 16" aria-hidden="true">
    <circle cx="3.5" cy="8" r="1.3" fill="currentColor" />
    <circle cx="8" cy="8" r="1.3" fill="currentColor" />
    <circle cx="12.5" cy="8" r="1.3" fill="currentColor" />
  </svg>
);
const ICON: Record<Result, React.ReactNode> = { idle: COPY_ICON, done: DONE_ICON, failed: FAILED_ICON };

/** Copies text and says how it went for COPY_MS after the last press (web clipboard API, no Tauri permission) */
function useCopy(): [Result, (text: string) => void] {
  const [result, setResult] = useState<Result>("idle");
  const [presses, setPresses] = useState(0);
  useEffect(() => {
    if (result === "idle") return;
    const timer = setTimeout(() => setResult("idle"), COPY_MS);
    return () => clearTimeout(timer);
  }, [result, presses]);
  const copy = (text: string) => {
    const said = (r: Result) => (setResult(r), setPresses((n) => n + 1));
    copyText(text).then(() => said("done"), () => said("failed"));
  };
  return [result, copy];
}

/** The copy icon: ✓ (or ×) and a tip for COPY_MS after a press; the screen reader hears the tip from the status line */
function CopyButton({ result, label, className, onCopy }: { result: Result; label: string; className: string; onCopy: () => void }) {
  return (
    <>
      <button className={`ib ${className}${result === "idle" ? "" : " done"}`} type="button" aria-label={label} title={label} data-result={result === "idle" ? undefined : result} onMouseDown={keepFocus} onClick={onCopy}>
        {ICON[result]}
        {result !== "idle" && <span className="tip" aria-hidden="true">{T.copy[result]}</span>}
      </button>
      <span className="sr" role="status">{result === "idle" ? "" : T.copy[result]}</span>
    </>
  );
}

/** The copy icon on a code block: copies the code as typed */
export function CodeCopy({ text }: { text: string }) {
  const [result, copy] = useCopy();
  return <CopyButton result={result} label={T.codeCopy} className="code-copy" onCopy={() => copy(text)} />;
}

/**
 * The actions under a finished answer (`.acts`, after its `.codex` in its `.reply`): one ⋯, a menu with Copy text (the
 * answer as shown) and Copy as Markdown (as Codex wrote it). After a copy, ⋯ shows ✓ (or ×) and a tip for COPY_MS.
 * Shown on hover or focus, and always on the latest reply (`.reply.latest`, app.css). The menu opens upward when there
 * is no room below it in the chat; ↑ ↓ Home End move, Tab stays inside, Esc or a click outside closes it and focus
 * goes back to ⋯.
 */
export function ReplyActions({ text, markdown }: { text: () => string; markdown: string }) {
  const [result, copy] = useCopy();
  const [open, setOpen] = useState(false);
  const [up, setUp] = useState(false);
  const more = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const items = () => [...(menu.current?.querySelectorAll<HTMLElement>("[role=menuitem]") ?? [])];
  const first = useRef<"first" | "last">("first");

  const close = () => {
    setOpen(false);
    more.current?.focus();
  };
  const focusItem = (at: "first" | "last") => {
    const list = items();
    (at === "first" ? list[0] : list.at(-1))?.focus();
  };
  const show = (at: "first" | "last") => {
    first.current = at;
    if (open) focusItem(at);
    else setOpen(true);
  };
  // before it is painted: below ⋯ if it fits above the chat's bottom edge, else above ⋯
  useLayoutEffect(() => {
    if (!open || !menu.current || !more.current) return setUp(false);
    const view = more.current.closest("main")?.getBoundingClientRect();
    const below = more.current.getBoundingClientRect().bottom + MENU_GAP + menu.current.getBoundingClientRect().height;
    setUp(!!view && below > view.bottom);
  }, [open]);
  useEffect(() => {
    if (!open) return;
    focusItem(first.current);
    // a press outside the menu (⋯ toggles on its own) closes it; once the press is done, focus goes back to ⋯ unless
    // the press put it in something that takes focus (a text box). Focusing in mousedown itself loses to WebKit, which
    // moves focus to the page after it (Tester, #61).
    const outside = (e: MouseEvent) => {
      const at = e.target as Node;
      if (menu.current?.contains(at) || more.current?.contains(at)) return;
      setOpen(false);
      const button = more.current;
      setTimeout(() => {
        const now = document.activeElement;
        if (!now || now === document.body || now === button) button?.focus();
      }, 0);
    };
    document.addEventListener("mousedown", outside, true);
    return () => document.removeEventListener("mousedown", outside, true);
  }, [open]);

  const onMenuKey = (e: React.KeyboardEvent) => {
    const list = items();
    const i = list.indexOf(document.activeElement as HTMLElement);
    const to = (n: number) => list[(n + list.length) % list.length]?.focus();
    const keys: Record<string, () => void> = {
      Escape: close,
      ArrowDown: () => to(i + 1),
      ArrowUp: () => to(i - 1),
      Home: () => to(0),
      End: () => to(list.length - 1),
      Tab: () => to(e.shiftKey ? i - 1 : i + 1),
    };
    const run = keys[e.key];
    if (!run) return;
    e.preventDefault();
    e.stopPropagation(); // Esc here closes the menu only: never the window's Esc (stop)
    run();
  };
  const onMoreKey = (e: React.KeyboardEvent) => {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    show(e.key === "ArrowDown" ? "first" : "last");
  };
  const pick = (what: () => string) => () => {
    close();
    copy(what());
  };

  return (
    <div className={open ? "acts open" : "acts"} role="group" aria-label={T.reply.group}>
      <button
        ref={more}
        className={`ib reply-more${result === "idle" ? "" : " done"}`}
        type="button"
        aria-label={T.reply.more}
        title={T.reply.more}
        aria-haspopup="menu"
        aria-expanded={open}
        data-result={result === "idle" ? undefined : result}
        onMouseDown={keepFocus}
        onClick={() => (open ? close() : show("first"))}
        onKeyDown={onMoreKey}
      >
        {result === "idle" ? MORE_ICON : ICON[result]}
        {result !== "idle" && <span className="tip" aria-hidden="true">{T.copy[result]}</span>}
      </button>
      {open && (
        <div ref={menu} className={up ? "menu up" : "menu"} role="menu" aria-label={T.reply.menu} onKeyDown={onMenuKey}>
          <button className="mi" type="button" role="menuitem" tabIndex={-1} onMouseDown={keepFocus} onClick={pick(text)}>
            {T.reply.copyText}
          </button>
          <button className="mi" type="button" role="menuitem" tabIndex={-1} onMouseDown={keepFocus} onClick={pick(() => markdown)}>
            {T.reply.copyMarkdown}
          </button>
        </div>
      )}
      <span className="sr" role="status">{result === "idle" ? "" : T.copy[result]}</span>
    </div>
  );
}
