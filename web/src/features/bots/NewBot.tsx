// The look of the New bot page (S33 PR 6b, "create" in docs/design/S33-bots/mock/D). Props only: the caller holds the
// draft, checks it (Rust has the last word) and passes error kinds; the words are fixed. It goes inside the page frame
// the Settings page uses (.pane.mem.settings > main > .col), whose field styles it takes.
import "./bots.css";
import { type ReactNode, useId, useRef, useState } from "react";
import { B } from "../../copy/bots.ts";
import { Chevron, Glyph } from "../../ui/icons.tsx";
import type { Engine } from "../../ui/icons.tsx";
import { T } from "../../copy/strings.ts";
import { effortWord } from "../model-picker/modelpick.ts";
import { BotAvatar, type BotColour } from "./BotAvatar.tsx";

const C = B.create;
export const INSTRUCTIONS_MAX = 2000;

/** `model` "": the model of the owner's last chat. `effort` null: none chosen. */
/** The colour a new bot starts with: the first of the 7 no bot has, else the least used one. Sand (8) is Default's alone. */
export function nextColour(used: BotColour[]): BotColour {
  const times = B.create.colours.map((_, i) => used.filter((c) => c === i + 1).length);
  return (times.indexOf(Math.min(...times)) + 1) as BotColour;
}

export type BotDraft = { name: string; role: string; colour: BotColour; instructions: string; engine: Engine; model: string; effort: string | null };
export type BotErrorKind = keyof typeof C.error;
export type BotErrors = Partial<Record<"name" | "role" | "instructions" | "form", BotErrorKind>>;

/** Characters as Rust counts them (not UTF-16 units) */
export const chars = (text: string) => [...text].length;

export const Field = ({ label, hint, error, children }: { label: string; hint?: ReactNode; error?: string | false; children: (id: string, describedBy: string | undefined) => ReactNode }) => {
  const id = useId();
  const says = [error && `${id}-e`, hint && `${id}-h`].filter(Boolean).join(" ") || undefined;
  return (
    <div className="fld">
      <label htmlFor={id}>{label}</label>
      <div className="v">
        {children(id, says)}
        {error && <p className="field-err" id={`${id}-e`} role="alert">{error}</p>}
        {hint && <p className="hint" id={`${id}-h`}>{hint}</p>}
      </div>
    </div>
  );
};

/** Role: the 7 presets, then Other…, or type one. Down or a click opens the list; Enter picks; Esc closes it. */
export function RoleField({ id, describedBy, value, colour, invalid, onChange, onPick }: {
  id: string; describedBy?: string; value: string; colour: BotColour; invalid: boolean; onChange: (role: string) => void;
  /** A preset was picked from the list */
  onPick?: (role: string) => void;
}) {
  const [open, setOpen] = useState(false);
  const [at, setAt] = useState(0);
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const options = [...B.roles, [C.other, C.otherNote]] as const;
  const preset = B.roles.findIndex(([name]) => name.toLowerCase() === value.trim().toLowerCase());
  const move = (to: number) => {
    setAt(to);
    list.current?.children[to]?.scrollIntoView?.({ block: "nearest" });
  };
  const show = () => {
    setAt(preset < 0 ? options.length - 1 : preset);
    setOpen(true);
  };
  const pick = (i: number) => {
    onChange(i === B.roles.length ? (preset < 0 ? value : "") : options[i][0]);
    if (i < B.roles.length) onPick?.(options[i][0]);
    setOpen(false);
    input.current?.focus();
  };
  return (
    <div className="bot-role" onBlur={(e) => { if (!e.currentTarget.contains(e.relatedTarget)) setOpen(false); }}>
      <input ref={input} id={id} className="field" role="combobox" value={value} autoComplete="off" spellCheck={false}
        aria-expanded={open} aria-controls={open ? `${id}-list` : undefined} aria-haspopup="listbox" aria-activedescendant={open ? `${id}-${at}` : undefined}
        aria-describedby={describedBy} aria-invalid={invalid || undefined}
        onClick={() => (open ? setOpen(false) : show())}
        onChange={(e) => {
          setOpen(false);
          onChange(e.target.value);
        }}
        onKeyDown={(e) => {
          if (e.nativeEvent.isComposing) return;
          if (e.key === "ArrowDown" || e.key === "ArrowUp") {
            e.preventDefault();
            if (!open) show();
            else move((at + (e.key === "ArrowDown" ? 1 : -1) + options.length) % options.length);
          } else if (open && e.key === "Enter") {
            e.preventDefault();
            pick(at);
          } else if (open && e.key === "Escape") {
            e.preventDefault();
            e.stopPropagation(); // closes the list only
            setOpen(false);
          }
        }} />
      <Chevron to="down" />
      {open && (
        <div ref={list} className="menu bot-roles" id={`${id}-list`} role="listbox" aria-label={C.role}>
          {options.map(([name, note], i) => (
            // a press must not take focus from the field
            <div key={name} id={`${id}-${i}`} role="option" className="opt" aria-selected={i === (preset < 0 ? B.roles.length : preset)} data-at={i === at || undefined}
              onPointerDown={(e) => e.preventDefault()} onMouseDown={(e) => e.preventDefault()} onClick={() => pick(i)}>
              <BotAvatar role={i === B.roles.length && preset < 0 && value.trim() ? value : name} colour={colour} />
              <span className="txt">{name}<small>{note}</small></span>
              {i === (preset < 0 ? B.roles.length : preset) && <Glyph name="ok" />}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

/** `models` and `efforts` are the chosen engine's and model's; no efforts: no Thinking row. `lastModel`: offer "Last used
 *  model" (Codex; a Claude bot always names one). `full`: the bot limit, which replaces the form. */
export function NewBot({ draft, errors = {}, models, efforts, lastModel = false, canSubmit, busy = false, full, onChange, onSubmit, onCancel }: {
  draft: BotDraft; errors?: BotErrors; models: { id: string; name: string }[]; efforts: string[]; lastModel?: boolean;
  canSubmit: boolean; busy?: boolean; full?: number;
  onChange: (change: Partial<BotDraft>) => void; onSubmit: () => void; onCancel: () => void;
}) {
  const head = useId();
  const group = useId();
  if (full !== undefined) {
    return (
      <section className="new-bot" aria-labelledby={head}>
        <h2 id={head}>{C.title}</h2>
        <p className="mem-lead">{C.full(full)}</p>
        <button type="button" className="act quiet" autoFocus onClick={onCancel}>{C.close}</button>
      </section>
    );
  }
  const used = chars(draft.instructions);
  const say = (kind?: BotErrorKind) => kind && C.error[kind];
  return (
    <form className="new-bot" aria-labelledby={head} noValidate onSubmit={(e) => {
      e.preventDefault();
      if (canSubmit && !busy) onSubmit();
    }}>
      <h2 id={head}>{C.title}</h2>
      <p className="mem-lead">{C.lead}</p>
      <div className="fld" role="radiogroup" aria-labelledby={`${group}-c`}>
        <span className="lb" id={`${group}-c`}>{C.colour}</span>
        <div className="v bot-look">
          <BotAvatar role={draft.role} colour={draft.colour} size={56} />
          <span className="swatches">
            {C.colours.map((name, i) => {
              const c = (i + 1) as BotColour;
              return <label key={c} title={name}><input type="radio" name={group} aria-label={name} checked={draft.colour === c} onChange={() => onChange({ colour: c })} /><i data-colour={c} /></label>;
            })}
          </span>
        </div>
      </div>
      <Field label={C.name} error={say(errors.name)}>
        {(id, d) => <input id={id} className="field" value={draft.name} required autoComplete="off" spellCheck={false} aria-invalid={!!errors.name || undefined} aria-describedby={d} onChange={(e) => onChange({ name: e.target.value })} />}
      </Field>
      <Field label={C.role} hint={C.roleHint} error={say(errors.role)}>
        {(id, d) => <RoleField id={id} describedBy={d} value={draft.role} colour={draft.colour} invalid={!!errors.role} onChange={(role) => onChange({ role })} />}
      </Field>
      <Field label={C.instructions} error={say(errors.instructions)} hint={<span className={used > INSTRUCTIONS_MAX ? "used over" : "used"}>{C.used(used, INSTRUCTIONS_MAX)}</span>}>
        {(id, d) => <textarea id={id} className="field" rows={5} value={draft.instructions} placeholder={C.instructionsPlaceholder} aria-invalid={!!errors.instructions || undefined} aria-describedby={d} onChange={(e) => onChange({ instructions: e.target.value })} />}
      </Field>
      <div className="fld">
        <span className="lb" id={`${group}-e`}>{C.engine}</span>
        <div className="v"><span className="lvl" role="group" aria-labelledby={`${group}-e`}>
          {(["codex", "claude"] as const).map((e) => <button key={e} type="button" aria-pressed={draft.engine === e} onClick={() => onChange({ engine: e })}>{T.engine[e]}</button>)}
        </span></div>
      </div>
      <Field label={C.model}>
        {(id) => (
          <span className="bot-select">
            <select id={id} className="field" value={draft.model} onChange={(e) => onChange({ model: e.target.value })}>
              {lastModel && <option value="">{C.lastModel}</option>}
              {models.map((m) => <option key={m.id} value={m.id}>{m.name}</option>)}
            </select>
            <Chevron to="down" />
          </span>
        )}
      </Field>
      {efforts.length > 0 && (
        <div className="fld">
          <span className="lb" id={`${group}-t`}>{C.thinking}</span>
          <div className="v"><span className="lvl" role="group" aria-labelledby={`${group}-t`}>
            {efforts.map((e) => <button key={e} type="button" aria-pressed={draft.effort === e} onClick={() => onChange({ effort: e })}>{effortWord(e)}</button>)}
          </span></div>
        </div>
      )}
      {errors.form && <p className="field-err" role="alert">{C.error[errors.form]}</p>}
      <div className="bot-foot">
        <button type="button" className="act quiet" onClick={onCancel}>{C.cancel}</button>
        <button type="submit" className="act" disabled={!canSubmit} aria-disabled={busy || undefined}>{C.submit}</button>
      </div>
    </form>
  );
}
