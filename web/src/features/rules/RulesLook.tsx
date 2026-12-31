// S36: how a bot's rules look: the line and the cards in the chat (PR 4) and the Rules section of Bot settings (PR 5).
// Markup only: what a line is and what a button does come from the caller; nothing here saves or calls Rust.
// Every rule is React text and shows in full: it is the owner's check of what is saved (story, decision 6).
import { useId, useLayoutEffect, useRef } from "react";
import { R } from "../../copy/rules.ts";
import { Glyph } from "../../ui/icons.tsx";
import "./rules.css";

export const RULES_MAX = 20;
export const RULE_CHARS = 200;
/** How many characters are too many; counted by code point, like the memory card */
export const tooMany = (text: string) => Math.max(0, [...text.trim()].length - RULE_CHARS); // Rust trims, then counts

/** The one-line field that grows with its text. `note`: the id of the line that says what is wrong with it */
function RuleField({ text, note, onText }: { text: string; note?: string; onText?: (text: string) => void }) {
  const box = useRef<HTMLTextAreaElement>(null);
  useLayoutEffect(() => {
    if (!box.current || globalThis.CSS?.supports?.("field-sizing", "content")) return; // rules.css does it; older macOS needs this
    box.current.style.height = "auto";
    box.current.style.height = `${box.current.scrollHeight}px`;
  });
  return <textarea ref={box} className="field" rows={1} aria-label={R.field} aria-invalid={!!note || undefined} aria-describedby={note} value={text} readOnly={!onText} onChange={(e) => onText?.(e.target.value)}
    onKeyDown={(e) => { if (e.key === "Enter" && !e.nativeEvent.isComposing) e.preventDefault(); }} />; // a rule is one line, and Enter never saves
}

export type RuleLineView =
  | { kind: "ask" | "edit" | keyof typeof R.chat.done; text: string }
  | { kind: "swap"; old: string; text: string }
  | { kind: "problem"; why: keyof typeof R.chat.problem };
/** `no` is the button with Esc: Don't add, Cancel or Keep old. `yes` is the last one: Add rule or Replace */
export type RuleAct = "no" | "edit" | "both" | "yes" | "undo" | "open";

/** `busy`: a save or Undo is in flight; buttons stay focusable but do nothing. `error`: why the last press saved nothing.
 *  `outside`: the card's rule may come from other text the chat read; the card says so before its buttons */
export function RuleLine({ line, bot, onAct, onText, host, busy, error, outside }: { line: RuleLineView; bot: string; onAct: (act: RuleAct) => void; onText?: (text: string) => void; host?: React.Ref<HTMLDivElement>; busy?: boolean; error?: string; outside?: boolean }) {
  const id = useId();
  const C = R.chat;
  const button = (act: RuleAct, label: string, off = false) => (
    <button key={act} className="mini" type="button" disabled={off} aria-disabled={busy || undefined} aria-keyshortcuts={act === "no" ? "Escape" : undefined} onClick={() => onAct(act)}>
      {label}{act === "no" && <kbd aria-hidden="true">Esc</kbd>}
    </button>
  );

  if (line.kind === "ask" || line.kind === "edit" || line.kind === "swap") {
    const over = line.kind === "edit" ? tooMany(line.text) : 0;
    const title = line.kind === "swap" ? C.swap : C.ask;
    const said = error && !over ? error : undefined;
    const about = [line.kind !== "edit" && `${id}t`, outside && `${id}o`, `${id}n`].filter(Boolean).join(" ");
    return (
      <div ref={host} className={`step flat mem-step ask-line rule-line${line.kind === "ask" ? "" : ` rule-${line.kind}`}${outside ? " rule-outside" : ""}`} role="group" aria-label={title} aria-describedby={about} data-kind="rule" data-testid="rule-card"
        onKeyDown={(e) => {
          if (e.key !== "Escape" || e.nativeEvent.isComposing) return;
          e.preventDefault();
          e.stopPropagation();
          onAct("no");
        }}>
        <div className="sum">
          <Glyph name="settings" />
          <span className="verb">{title}</span>
          {line.kind === "ask" && <span className="tgt say" id={`${id}t`}>“{line.text}”</span>}
          {line.kind === "swap" && <span className="tgt say two" id={`${id}t`}><i>{C.old}</i> <span>“{line.old}”</span> <i>{C.new}</i> <span>“{line.text}”</span></span>}
          {line.kind === "edit" && <div className="rule-box"><RuleField text={line.text} note={over || said ? `${id}e` : undefined} onText={onText} /></div>}
          {over > 0 && <span className="warn bad" id={`${id}e`} role="status">{C.tooLong(over)}</span>}
          {said && <span className="warn bad" id={`${id}e`} role="alert">{said}</span>}
          {outside && <span className="from" id={`${id}o`}>{line.kind === "swap" ? C.outsideSwap : C.outside}</span>}
          <span className="warn" id={`${id}n`}>{line.kind === "swap" ? C.swapNote : C.askNote(bot)}</span>
          <span className="meta">
            {line.kind === "ask" && [button("no", C.dontAdd), button("edit", C.edit), button("yes", R.add)]}
            {line.kind === "edit" && [button("no", R.cancel), button("yes", R.add, over > 0 || !line.text.trim())]}
            {line.kind === "swap" && [button("no", C.keepOld), button("both", C.keepBoth), button("yes", C.replace)]}
          </span>
        </div>
      </div>
    );
  }

  const problem = line.kind === "problem";
  return (
    <div ref={host} tabIndex={-1} className={`step flat mem-step rule-line${line.kind === "removed" ? " off" : ""}`} role="status" data-kind="rule" data-state={problem ? "declined" : "done"} data-testid="rule-line">
      <div className="sum">
        <Glyph name={problem ? "no" : "settings"} />
        {problem ? <span className="verb wrap">{C.problem[line.why](bot)}</span> : <><span className="verb">{C.done[line.kind]}</span>{line.text !== "" && <span className="tgt say">“{line.text}”</span>}</>}
        {line.kind === "removed" && <span className="warn">{C.removedNote}</span>}
        {error && <span className="warn bad">{error}</span>}
        {(line.kind === "added" || line.kind === "replaced") && <span className="meta">{button("undo", R.undo)}</span>}
        {problem && <span className="meta">{button("open", C.openRules)}</span>}
      </div>
    </div>
  );
}

/** `gone`: just deleted, its row holds the Undo. `error`: why that Undo saved nothing */
export type RuleRow = { id: string; text: string; gone?: boolean; error?: string };
/** The open field: over the row `id`, or a new rule (`id: null`). `error`: why this text was refused
 *  (R.settings.refused). It keeps Save off like a text that is too long, so the caller keeps `text` and clears `error` on the next change.
 *  `failed`: the write itself failed, so Save stays on. `held`: another row or leaving was refused while this is unsaved */
export type RulePanel = { id: string | null; text: string; error?: string; failed?: string; held?: string };

/** The Rules section, under Instructions (Default: under its Role). `rows: null`: the rules can't be read, so nothing here can write over them */
export function RulesSection({ bot, rows, busy, panel, onAdd, onEdit, onUndo, onText, onDelete, onCancel, onSave, onRetry, onShow, noFinder }: {
  bot: string; rows: RuleRow[] | null; panel?: RulePanel;
  /** a read or write is in flight: Try again waits */
  busy?: boolean;
  onAdd: () => void; onEdit: (id: string) => void; onUndo: (id: string) => void; onText?: (text: string) => void;
  onDelete: () => void; onCancel: () => void; onSave: () => void; onRetry: () => void;
  /** only when the refused file is `rules.json`; `noFinder`: the last press showed nothing */
  onShow?: () => void; noFinder?: boolean;
}) {
  const id = useId();
  const S = R.settings;
  const title = <h3 id={`${id}t`}>{S.title}</h3>;
  if (!rows) return (
    <>
      {title}
      <p className="rule-err" role="alert">{S.unreadable(bot)}</p>
      {onShow && <p className="why rule-stuck">{S.stuck}</p>}
      <div className="rule-bar">
        <button type="button" className="act quiet" data-retry aria-disabled={busy || undefined} onClick={onRetry}>{S.tryAgain}</button>
        {onShow && <button type="button" className="act quiet" onClick={onShow}>{S.show}</button>}
      </div>
      {noFinder && <p className="rule-err" role="alert">{S.noFinder}</p>}
    </>
  );

  const over = panel ? tooMany(panel.text) : 0;
  const error = over ? S.tooLong(over) : panel?.error;
  const said = error ?? panel?.held; // why it can't be saved outlasts "Save or cancel…"
  const box = panel && (
    <div className="mem-panel" role="group" aria-label={R.field} onKeyDown={(e) => {
      if (e.key !== "Escape" || e.nativeEvent.isComposing) return;
      e.preventDefault(); // Esc closes the field, not the page
      e.stopPropagation();
      onCancel();
    }}>
      <RuleField text={panel.text} note={error ? `${id}e` : undefined} onText={onText} />
      {said ? <p key={panel.held ? "held" : "why"} className="rule-err" id={`${id}e`} role={panel.held ? "alert" : "status"}>{said}</p> : panel.failed && <p className="rule-err" role="alert">{panel.failed}</p>}
      <div className="bar">
        {panel.id !== null && <button type="button" className="act quiet flat" onClick={onDelete}>{S.delete}</button>}
        <button type="button" className="act quiet" onClick={onCancel}>{R.cancel}</button>
        <button type="button" className="act" disabled={!!error || !panel.text.trim()} onClick={onSave}>{S.save}</button>
      </div>
    </div>
  );
  const full = rows.filter((r) => !r.gone).length >= RULES_MAX;
  return (
    <>
      {title}
      <p className="why">{S.why(bot)}</p>
      {rows.length === 0 ? <p className="mem-lead">{S.none}</p> : (
        <ul className="mem-list" aria-labelledby={`${id}t`}>
          {rows.map((r) => (
            <li key={r.id}>
              {r.gone ? <div className="mem-gone"><span role="status">{S.deleted}</span>{r.error && <span className="rule-err" role="alert">{r.error}</span>}<button type="button" className="mini" data-undo={r.id} onClick={() => onUndo(r.id)}>{R.undo}</button></div>
                : panel?.id === r.id ? box
                : <button type="button" className="mem-row" data-row={r.id} onClick={() => onEdit(r.id)}><span className="txt">{r.text}</span></button>}
            </li>
          ))}
        </ul>
      )}
      {panel?.id === null ? box : full ? (
        <div className="rule-full"><button type="button" className="act quiet" data-add aria-disabled="true" aria-describedby={`${id}f`}>{R.add}</button><p className="why" id={`${id}f`}>{S.full}</p></div>
      ) : <button type="button" className="act quiet add" data-add onClick={onAdd}>{R.add}</button>}
      {rows.length > 0 && <p className="why rule-when">{S.when}</p>}
    </>
  );
}
