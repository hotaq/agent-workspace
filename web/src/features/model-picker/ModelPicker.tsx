// S14: the model and thinking picker, a quiet button in the text box before the context ring and the menu it opens
// upward (docs/design/S14-model-picker/spec.md, owner's direction C). Props, ARIA, labels, keys and data-* are the
// logic's; the look (app.css) follows the spec. It is a fragment: the button and the menu are children of `.box`.
import { useEffect, useRef, useState } from "react";
import { T } from "../../copy/strings.ts";
import { Chevron, Glyph } from "../../ui/icons.tsx";
import { type Model, type PickView, effortFor, effortWord } from "./modelpick.ts";
import { GroupLabel } from "../claude/ClaudeLook.tsx";
import { Thinking } from "./Thinking.tsx";

export function ModelPicker({ view, onChoose, onDone, claude }: {
  view: PickView;
  /** A model with its effort: Rust saves it per chat and sends it with the next message */
  onChoose: (model: Model, effort: string | null) => void;
  /** Enter on the slider, or the end of a press on it: the menu closes and the text box takes focus */
  onDone: () => void;
  claude?: { rows: React.ReactNode; onOpen: () => void; focusKey: string | null };
}) {
  const [open, setOpen] = useState(false);
  const btn = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  /** A model was picked: focus goes to the slider once it is drawn */
  const toSlider = useRef(false);
  const live = view?.kind === "live" || claude !== undefined;
  const claudeOpen = useRef(claude?.onOpen);
  claudeOpen.current = claude?.onOpen;
  const rows = "[role=menuitemradio]:not(:disabled), [role=menuitem]:not(:disabled)";
  const M = T.model;

  useEffect(() => {
    if (!open) return;
    claudeOpen.current?.();
    (menu.current?.querySelector<HTMLElement>("[aria-checked=true]") ?? menu.current?.querySelector<HTMLElement>(rows))?.focus();
    const away = (e: PointerEvent) => {
      if (!menu.current?.contains(e.target as Node) && !btn.current?.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("pointerdown", away);
    return () => document.removeEventListener("pointerdown", away);
  }, [open]);
  useEffect(() => {
    if (open && document.activeElement === btn.current) {
      menu.current?.querySelector<HTMLElement>(rows)?.focus();
    }
  }, [open, claude?.focusKey]);
  // after a model was picked: the slider of that model; a model with no efforts has none, so its row keeps focus (a click
  // doesn't focus a button in WebKit)
  useEffect(() => {
    if (!toSlider.current) return;
    toSlider.current = false;
    (menu.current?.querySelector<HTMLElement>("[role=slider]") ?? menu.current?.querySelector<HTMLElement>("[aria-checked=true]"))?.focus();
  });
  useEffect(() => {
    if (!live) setOpen(false); // the list went away: nothing to choose from
  }, [live]);

  if (view === null && !claude) return null;
  const effort = view?.effort ?? null;
  const effortText = effort === null ? null : effortWord(effort);
  if (view?.kind === "locked" && !claude) {
    const text = view.loading ? M.loading(view.name, effortText) : M.keeps(view.name, effortText);
    return (
      <button className="pick-in" type="button" aria-disabled="true" title={text} aria-label={text} data-locked="" data-solo={effortText === null || undefined}>
        <span className="pm">{view.name}</span>
        {effortText !== null && <span className="pe">{effortText}</span>}
      </button>
    );
  }

  const model = view?.kind === "live" ? view.model : null;
  const models = view?.kind === "live" ? view.models : [];
  const name = model?.name ?? (view?.kind === "locked" ? view.name : M.label);
  const text = M.button(name, effortText);
  const onMenuKey = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation(); // closes the menu only (not Stop, not Decline)
      setOpen(false);
      btn.current?.focus();
    } else if (e.key === "Tab") {
      // from a model row, Tab goes on to the slider (the next stop in the menu); from anywhere else it leaves the menu
      const onRow = (e.target as HTMLElement).matches(rows);
      if (!(onRow && !e.shiftKey && menu.current?.querySelector("[role=slider]"))) setOpen(false);
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp" || e.key === "Home" || e.key === "End") {
      const items = [...(menu.current?.querySelectorAll<HTMLElement>(rows) ?? [])];
      const at = items.indexOf(document.activeElement as HTMLElement);
      if (at < 0) return; // not on a model: the slider's own keys (it stops them first)
      e.preventDefault();
      const next = e.key === "Home" ? 0 : e.key === "End" ? items.length - 1 : (at + (e.key === "ArrowDown" ? 1 : -1) + items.length) % items.length;
      items[next]?.focus();
    }
  };
  const pickModel = (m: Model) => {
    toSlider.current = true;
    onChoose(m, effortFor(m, effort));
  };
  return (
    <>
      <button
        ref={btn}
        className="pick-in"
        type="button"
        aria-haspopup="menu"
        aria-expanded={open}
        title={text}
        aria-label={text}
        data-solo={effortText === null || undefined}
        onClick={() => {
          btn.current?.focus(); // WebKit doesn't focus a clicked button
          setOpen((o) => !o);
        }}
        onKeyDown={(e) => {
          if (e.key === "ArrowUp" || e.key === "ArrowDown") {
            e.preventDefault();
            if (open) menu.current?.querySelector<HTMLElement>(rows)?.focus();
            else setOpen(true);
          }
        }}
      >
        <span className="pm">{name}</span>
        {effortText !== null && <span className="pe">{effortText}</span>}
        <Chevron to="down" />
      </button>
      {open && (
        <div ref={menu} className="menu wide pick-menu" role="menu" aria-label={M.menu} onKeyDown={onMenuKey}>
          {/* only the list scrolls: Thinking stays in view under it, however long the list is */}
          <div className="pick-list">
          {claude ? (models.length > 0 && <GroupLabel engine="codex" />) : <div className="menu-label" aria-hidden="true">{M.label}</div>}
          {models.map((m) => (
            <button key={m.id} className="mi two" type="button" role="menuitemradio" aria-checked={m.id === model?.id} tabIndex={-1} onClick={() => pickModel(m)}>
              <span className="txt">
                {m.name}
                {m.description !== null && <small>{m.description}</small>}
              </span>
              {m.id === model?.id && <span className="ck"><Glyph name="ok" /></span>}
            </button>
          ))}
          {claude && <div onClick={(e) => { if ((e.target as Element).closest("button:not(:disabled)")) setOpen(false); }}>
            <GroupLabel engine="claude" />
            {claude.rows}
          </div>}
          </div>
          {model && <Thinking
            key={model.id}
            efforts={model.efforts}
            value={effort}
            onStep={(f) => onChoose(model, f)}
            onDone={() => {
              setOpen(false);
              onDone();
            }}
          />}
        </div>
      )}
    </>
  );
}
