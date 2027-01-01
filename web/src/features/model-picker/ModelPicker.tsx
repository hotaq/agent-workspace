// S14: the model and thinking picker, a quiet button in the text box before the context ring and the menu it opens
// upward (docs/design/S14-model-picker/spec.md, owner's direction C). Props, ARIA, labels, keys and data-* are the
// logic's; the look (app.css) follows the spec. It is a fragment: the button and the menu are children of `.box`.
// S16 (owner's pick C v2, docs/design/S16-engine-switch/DECISION.md): with more than one provider, a column of provider
// marks sits left of the list; the rules (which one is locked, what it shows) come from providers.ts, this only draws them.
import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { T } from "../../copy/strings.ts";
import { Chevron, EngineIcon, Glyph } from "../../ui/icons.tsx";
import { type Model, type PickView, effortFor, effortWord } from "./modelpick.ts";
import { isOlderClaudeModel, type ProviderId, type ProviderView, type Providers } from "./providers.ts";
import { ClaudeStateRow } from "../claude/ClaudeLook.tsx";
import { Thinking } from "./Thinking.tsx";

/** One line under the list: why this chat can't move to a provider (S18 L4: a folder, or a note only Codex may see) */
function LockNote({ lock, provider }: { lock: NonNullable<Providers["lock"]>; provider: string }) {
  const L = T.model.lock;
  if (lock.why === "note") {
    const [before, after] = L.note(provider);
    return <p className="eng-note why">{before}<b>“{lock.note ?? "a note"}”</b>{after}</p>;
  }
  if (lock.why === "note_unlisted") return <p className="eng-note why">{L.unlisted(provider)}</p>;
  if (lock.why === "note_history_unknown") return <p className="eng-note why">{L.history(provider)}</p>;
  return <p className={lock.why === "folder" ? "eng-note why" : "eng-note"}>{lock.why === "folder" ? L.folder : L.started(provider)}</p>;
}

export function ModelPicker({ view, onChoose, onDone, providers, running }: {
  view: PickView;
  /** A model with its effort: Rust saves it per chat and sends it with the next message */
  onChoose: (model: Model, effort: string | null) => void;
  /** Enter on the slider: the menu closes and the text box takes focus (letting go of a press on it only picks) */
  onDone: () => void;
  providers: Providers;
  /** A reply runs: a model picked now starts after it */
  running?: boolean;
}) {
  const [open, setOpen] = useState(false);
  /** The provider whose models the list shows (the chat's own one when the menu opens) */
  const [shown, setShown] = useState<ProviderId>(providers.current);
  const [tip, setTip] = useState<{ text: string; top: number; left: number } | null>(null);
  const btn = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const col = useRef<HTMLDivElement>(null);
  /** A model was picked: focus goes to the slider once it is drawn */
  const toSlider = useRef(false);
  const many = providers.list.length > 1;
  const live = view?.kind === "live" || providers.canSwitch;
  const onOpens = useRef<(() => void)[]>([]);
  onOpens.current = providers.list.flatMap((p) => (p.onOpen && !p.locked ? [p.onOpen] : [])); // a locked one is not asked about
  const focusKey = providers.list.map((p) => p.focusKey ?? "").join("|");
  const rows = "[role=menuitemradio]:not(:disabled), [role=menuitem]:not(:disabled)";
  const tabs = "[role=tab]";
  const M = T.model;
  const panel = useId();

  useEffect(() => {
    if (!open) setShown(providers.current); // the chat moved to another provider while the menu was shut: it opens on that one (S16)
  }, [providers.current]); // eslint-disable-line react-hooks/exhaustive-deps -- the menu's own opening is handled below
  useEffect(() => {
    if (!open) {
      setShown(providers.current); // the next opening starts on the chat's own provider (set before it draws: focus goes to its row)
      return;
    }
    setTip(null);
    for (const f of onOpens.current) f(); // once per opening: ask each provider for its state again
  }, [open]);
  useEffect(() => {
    if (!open) return;
    // no row to land on (locked, or no list): focus goes to the slider (S23)
    (menu.current?.querySelector<HTMLElement>("[aria-checked=true]:not(:disabled)") ?? menu.current?.querySelector<HTMLElement>(rows) ?? menu.current?.querySelector<HTMLElement>("[role=slider]"))?.focus();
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
  }, [open, focusKey]);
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
  // the column's bottom edge fades only while it can still scroll down (the marks under it are out of view)
  useLayoutEffect(() => {
    const c = col.current;
    if (!c) return;
    const mark = () => c.toggleAttribute("data-more", c.scrollTop + c.clientHeight < c.scrollHeight - 1);
    mark();
    c.addEventListener("scroll", mark, { passive: true });
    const seen = new ResizeObserver(mark);
    seen.observe(c);
    return () => {
      c.removeEventListener("scroll", mark);
      seen.disconnect();
    };
  }, [open, many]);

  if (view === null && !providers.canSwitch) return null;
  const effort = view?.effort ?? null;
  const effortText = effort === null ? null : effortWord(effort);
  const currentMark = many && <EngineIcon engine={providers.current} />;
  if (view?.kind === "locked" && !providers.canSwitch) {
    const text = view.loading ? M.loading(view.name, effortText) : M.keeps(view.name, effortText);
    return (
      <button className="pick-in" type="button" aria-disabled="true" title={text} aria-label={text} data-locked="" data-solo={effortText === null || undefined}>
        {currentMark}
        <span className="pm">{view.name}</span>
        {effortText !== null && <span className="pe">{effortText}</span>}
      </button>
    );
  }

  const model = view?.kind === "live" ? view.model : null;
  const models = view?.kind === "live" ? view.models : [];
  const name = model?.name ?? (view?.kind === "locked" ? view.name : M.label);
  const text = M.button(name, effortText);
  const nameOf = (id: ProviderId) => providers.list.find((p) => p.id === id)?.name ?? id;
  /** Not set up, and this chat could move to it: a locked one only says its name (the note under the list says why) */
  const needs = (p: ProviderView) => p.status === "needs" && !p.locked;
  const label = (p: ProviderView) => (needs(p) ? M.needs(p.name) : p.name);
  const pv = providers.list.find((p) => p.id === shown) ?? providers.list[0];

  const showTip = (el: HTMLElement, p: ProviderView) => {
    const m = menu.current;
    if (!m) return;
    const mr = m.getBoundingClientRect();
    const r = el.getBoundingClientRect();
    // beside the mark, to its right: it never covers the mark above or below it
    setTip({ text: label(p), top: r.top + r.height / 2 - mr.top - m.clientTop, left: r.right - mr.left - m.clientLeft });
  };
  /** `commit` false: only focus moved (arrow keys); a mark that moves the chat waits for a click, Enter or Space */
  const pickProvider = (p: ProviderView, commit = true) => {
    if (p.locked) return; // aria-disabled: the note under the list says why
    if (p.switchTo) {
      // S16: an empty Claude chat goes back to Codex at once; the menu closes, the new chat takes the box
      if (!commit || p.disabled) return;
      setOpen(false);
      p.switchTo();
      return;
    }
    setShown(p.id);
  };
  const onMenuKey = (e: React.KeyboardEvent) => {
    const at = e.target as HTMLElement;
    const onTab = at.matches(tabs);
    const onRow = at.matches(rows);
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation(); // closes the menu only (not Stop, not Decline)
      setOpen(false);
      btn.current?.focus();
    } else if (e.key === "Tab") {
      // from a mark, Tab goes into its list; from a row, on to the slider (Shift: back to the marks); else it leaves the menu
      const first = menu.current?.querySelector<HTMLElement>(`.pick-list :is(${rows})`);
      const mark = menu.current?.querySelector<HTMLElement>(`${tabs}[aria-selected=true]`);
      if (onTab && !e.shiftKey && first) {
        e.preventDefault();
        first.focus();
      } else if (onRow && e.shiftKey && mark) {
        e.preventDefault();
        mark.focus();
      } else if (!(onRow && !e.shiftKey && menu.current?.querySelector("[role=slider]"))) setOpen(false);
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp" || e.key === "Home" || e.key === "End") {
      const items = [...(menu.current?.querySelectorAll<HTMLElement>(onTab ? tabs : rows) ?? [])];
      const i = items.indexOf(document.activeElement as HTMLElement);
      if (i < 0) return; // not on a model or a mark: the slider's own keys (it stops them first)
      e.preventDefault();
      const next = e.key === "Home" ? 0 : e.key === "End" ? items.length - 1 : (i + (e.key === "ArrowDown" ? 1 : -1) + items.length) % items.length;
      items[next]?.focus();
      if (onTab) {
        const p = providers.list[next];
        if (p) pickProvider(p, false);
      }
    } else if (e.key === "ArrowRight" && onTab) {
      e.preventDefault();
      menu.current?.querySelector<HTMLElement>(`.pick-list :is(${rows})`)?.focus();
    } else if (e.key === "ArrowLeft" && onRow && many) {
      e.preventDefault();
      menu.current?.querySelector<HTMLElement>(`${tabs}[aria-selected=true]`)?.focus();
    }
  };
  const pickModel = (m: Model) => {
    toSlider.current = true;
    onChoose(m, effortFor(m, effort));
  };

  /** S37: a Claude chat that has started picks from its own list, as a Codex chat does */
  const started = pv.id === "claude" && providers.current === "claude" && providers.lock?.why === "started" && (pv.models !== null || pv.setup?.kind === "checking") && models.length > 0;
  const note = (m: Model) => (started && isOlderClaudeModel(m.id) ? M.older : m.description ?? (started ? M.note[m.id] ?? null : null));
  const ownRows = models.length > 0
    ? models.map((m) => (
      <button key={m.id} className="mi two" type="button" role="menuitemradio" aria-checked={pv.id === providers.current && m.id === model?.id} tabIndex={-1} disabled={pv.locked && !started || pv.disabled} onClick={() => pickModel(m)}>
        <span className="txt">
          {m.name}
          {note(m) !== null && <small>{note(m)}</small>}
        </span>
        {pv.id === providers.current && m.id === model?.id && <span className="ck"><Glyph name="ok" /></span>}
      </button>
    ))
    : many && (
      <button className="mi two" type="button" role="menuitem" tabIndex={-1} disabled>
        <span className="txt">{view?.kind === "locked" && !view.loading ? M.noList.failed : M.noList.loading}</span>
      </button>
    );
  const otherRows = (p: ProviderView) => {
    if (p.models) {
      return p.models.map((m) => (
        <button key={m.id} className="mi two" type="button" role="menuitemradio" aria-checked={p.selected === m.id} tabIndex={-1} disabled={p.disabled || p.locked || !p.choose} onClick={() => p.choose?.(m.id)}>
          <span className="txt">
            {m.name}
            {m.description !== null && <small>{m.description}</small>}
          </span>
          {p.selected === m.id && <span className="ck"><Glyph name="ok" /></span>}
        </button>
      ));
    }
    const s = p.setup;
    if (!s) return null;
    const act = s.act ?? (() => {});
    switch (s.kind) {
      case "download":
        return <button className="mi two" type="button" role="menuitem" tabIndex={-1} onClick={act}>{T.claude.download}</button>;
      case "sign_in":
        return <ClaudeStateRow state="out" onAct={act} />;
      case "failed":
        return <ClaudeStateRow state="failed" onAct={act} />;
      case "downloading":
        return <ClaudeStateRow state="downloading" onAct={act} />;
      default:
        return (
          <button className="mi two" type="button" role="menuitem" tabIndex={-1} disabled>
            {s.kind === "unsupported" ? T.claude.unsupported : s.kind === "signing_in" ? T.claude.signIn.waiting : T.claude.checking}
          </button>
        );
    }
  };

  /** A started Claude chat with no list to pick from: its rows are locked, the Thinking slider is not (S23) */
  const stays = pv.id === "claude" && providers.current === "claude" && pv.models !== null && !pv.choose && !started;
  const list = (
    // only the list scrolls: Thinking stays in view under it, however long the list is
    <div className="pick-list" id={many ? panel : undefined} role={many ? "tabpanel" : undefined} aria-label={many ? pv.name : undefined}>
      <div className="menu-label" aria-hidden="true">{many ? pv.name : M.label}</div>
      {pv.id === "codex" || started
        ? ownRows
        : <div className="pick-rows" onClick={(e) => { if ((e.target as Element).closest("button:not(:disabled)")) setOpen(false); }}>{otherRows(pv)}</div>}
      {started && running ? <p className="eng-note">{M.afterReply}</p> : stays ? <p className="eng-note">{M.stays(name)}</p> : many && providers.lock && <LockNote lock={providers.lock} provider={nameOf(providers.lock.provider)} />}
      {many && pv.id === "claude" && providers.switching !== null && <p className="eng-note">{providers.switching === "wait" ? M.switchWait : M.switchNow}</p>}
    </div>
  );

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
        {currentMark}
        <span className="pm">{name}</span>
        {effortText !== null && <span className="pe">{effortText}</span>}
        <Chevron to="down" />
      </button>
      {open && (
        <div ref={menu} className={many ? "menu wide pick-menu has-eng" : "menu wide pick-menu"} role="menu" aria-label={M.menu} onKeyDown={onMenuKey}>
          {many ? (
            <div className="eng-body">
              <div ref={col} className="eng-col" role="tablist" aria-label={M.providers} aria-orientation="vertical" onScroll={() => setTip(null)}>
                {providers.list.map((p) => (
                  <button
                    key={p.id}
                    className="eng-pv"
                    type="button"
                    role="tab"
                    tabIndex={-1}
                    aria-label={label(p)}
                    aria-selected={p.id === pv.id}
                    aria-controls={p.id === pv.id ? panel : undefined}
                    aria-disabled={p.locked || undefined}
                    data-provider={p.id}
                    onClick={(e) => {
                      e.currentTarget.focus(); // WebKit doesn't focus a clicked button
                      pickProvider(p);
                    }}
                    onPointerEnter={(e) => showTip(e.currentTarget, p)}
                    onPointerLeave={() => setTip(null)}
                    onFocus={(e) => showTip(e.currentTarget, p)}
                    onBlur={() => setTip(null)}
                  >
                    <EngineIcon engine={p.id} />
                    {needs(p) && <span className="dot" aria-hidden="true" />}
                  </button>
                ))}
              </div>
              {list}
            </div>
          ) : list}
          {tip && <span className="tip eng-tip" role="tooltip" style={{ top: tip.top, left: tip.left }}>{tip.text}</span>}
          {/* Thinking is the chat's own engine's (Codex, or Claude since S23): it shows with that list only */}
          {model && pv.id === providers.current && <Thinking
            key={model.id}
            efforts={model.efforts}
            value={effort}
            onStep={(f) => onChoose(model, f)}
            onDone={() => { // Enter on the slider (letting go of a press only picks)
              setOpen(false);
              onDone();
            }}
          />}
        </div>
      )}
    </>
  );
}
