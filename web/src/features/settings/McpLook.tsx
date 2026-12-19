// S27 PR 2: how the MCP servers part of Settings looks (direction A, one page with the form inline; the owner picked
// it 2026-12-19 from Shared/team/agent-workspace/S27-mcp-shots). Display only, like NotesLook: every piece takes props
// and calls back; no state, no invoke. Dev 2 wires it (the list, the native confirmation, the Keychain) after PR 1.
// Rule 9: a server shows its name and status only. A saved command, args, address, env value or header is never
// given to this file: the form shows it as "set" with Replace (Security, X2). Words: copy/settings.ts.
import { useId, type ReactNode } from "react";
import { S } from "../../copy/settings.ts";
import { Glyph } from "../../ui/icons.tsx";

const M = S.mcp;
/** On: switched on, no chat uses it now. Running: a chat uses it now. Failed: it is on and couldn't start */
export type McpStatus = "on" | "running" | "failed" | "off";
/** `why`: a key of S.mcp.why when it failed. `gone`: just removed, Undo still possible */
export type McpServer = { name: string; status: McpStatus; why?: string; gone?: boolean };
export type McpKind = "program" | "url";
/** A row being typed in the form. A saved one is only its name (`saved.vars`) */
export type McpVar = { name: string; value: string };
/** Error kinds (keys of S.mcp.error) under the field they belong to; `form` above the buttons */
export type McpErrors = { name?: string; target?: string; form?: string };

const X = <svg className="ico" viewBox="0 0 16 16" aria-hidden="true"><path d="M4.5 4.5l7 7M11.5 4.5l-7 7" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" /></svg>;
const say = (kind: string) => M.error[kind] ?? M.error.other;

/** The section: title, lead, the list (or the empty line), the form or Add a server, then when changes apply.
 *  `editing`: the server whose form is open; the form takes its row's place. Otherwise an open `form` (adding)
 *  takes the place of Add a server, so there is never a second Add. */
export const McpServers = ({ servers, editing, form, onToggle, onEdit, onRemove, onUndo, onAdd }: {
  servers: McpServer[]; editing?: string; form?: ReactNode;
  onToggle: (name: string) => void; onEdit: (name: string) => void; onRemove: (name: string) => void; onUndo: (name: string) => void; onAdd: () => void;
}) => (
  <>
    <div className="mem-head"><h2>{M.title}</h2></div>
    <p className="mem-lead">{M.lead}</p>
    {servers.length
      ? <ul className="srv-list" aria-label={M.title}>
          {servers.map((s) => s.name === editing
            ? <li key={s.name} className="srv-edit">{form}</li>
            : <ServerRow key={s.name} server={s} onToggle={onToggle} onEdit={onEdit} onRemove={onRemove} onUndo={onUndo} />)}
        </ul>
      : <p className="srv-empty">{M.empty}</p>}
    {editing === undefined && (form ?? <button type="button" className="act quiet add" onClick={onAdd}><Glyph name="plus" />{M.add}</button>)}
    <p className="srv-foot">{M.foot}</p>
  </>
);

/** One server: name (mono) and status, then on/off, edit and remove (32 px each, 12 px apart) */
export const ServerRow = ({ server: s, onToggle, onEdit, onRemove, onUndo }: {
  server: McpServer; onToggle: (name: string) => void; onEdit: (name: string) => void; onRemove: (name: string) => void; onUndo: (name: string) => void;
}) => s.gone
  ? <li className="srv gone">
      <span className="who"><span className="nm">{s.name}</span><span className="st" role="status">{M.removed}</span></span>
      <button type="button" className="act quiet" onClick={() => onUndo(s.name)}>{M.undo}</button>
    </li>
  : <li className="srv">
      <span className="who">
        <span className="nm">{s.name}</span>
        <span className="st" data-status={s.status}>{M.status[s.status]}</span>
        {s.status === "failed" && <span className="st">{M.why[s.why ?? "other"] ?? M.why.other}</span>}
      </span>
      <span className="tools">
        <button type="button" className="sw" role="switch" aria-checked={s.status !== "off"} aria-label={M.use(s.name)} onClick={() => onToggle(s.name)} />
        <button type="button" className="icon" aria-label={M.edit(s.name)} title={M.editTip} onClick={() => onEdit(s.name)}><Glyph name="edit" /></button>
        <button type="button" className="icon" aria-label={M.remove(s.name)} title={M.removeTip} onClick={() => onRemove(s.name)}><Glyph name="trash" /></button>
      </span>
    </li>;

/** A text field with its label, and its error or hint under it */
const Field = ({ label, hint, error, children }: { label: string; hint?: string; error?: string; children: (id: string, describedBy: string) => ReactNode }) => {
  const id = useId();
  return (
    <div className="fld">
      <label htmlFor={id}>{label}</label>
      {children(id, `${id}-d`)}
      {error ? <p className="field-err" id={`${id}-d`} role="alert">{say(error)}</p> : hint && <p className="hint" id={`${id}-d`}>{hint}</p>}
    </div>
  );
};
const MONO = { spellCheck: false, autoCapitalize: "off", autoCorrect: "off", autoComplete: "off" } as const;

/** A saved value: its name, "set", Replace. The value itself never reaches the screen */
const Saved = ({ label, onReplace }: { label: string; onReplace: () => void }) => (
  <div className="set"><span className="k">{label}</span><span className="v">{M.set}</span>
    <button type="button" className="act quiet" aria-label={M.replaceOf(label)} onClick={onReplace}>{M.replace}</button></div>
);

/** Add or edit one server. Edit: `saved.target` true shows the saved program line (or address) as set; Replace
 *  calls `onReplace("target")` and the caller passes `saved.target` false to show the fields again. Saved variables
 *  are names only, each with Replace (`onReplace(name)`). Submitting opens the Mac's own confirmation (rule 7). */
export const ServerForm = ({ mode, name, kind, target, args, vars, saved, errors = {}, canSubmit, onName, onKind, onTarget, onArgs, onVar, onAddVar, onRemoveVar, onReplace, onCancel, onSubmit, onRemove }: {
  mode: "add" | "edit"; name: string; kind: McpKind; target: string; args: string; vars: McpVar[];
  saved?: { target: boolean; vars: string[] }; errors?: McpErrors; canSubmit: boolean;
  onName: (v: string) => void; onKind: (k: McpKind) => void; onTarget: (v: string) => void; onArgs: (v: string) => void;
  onVar: (i: number, v: McpVar) => void; onAddVar: () => void; onRemoveVar: (i: number) => void; onReplace?: (what: string) => void;
  onCancel: () => void; onSubmit: () => void; onRemove?: () => void;
}) => {
  const head = useId();
  const showTarget = !saved?.target;
  return (
    <form className="srv-form" aria-labelledby={head} noValidate onSubmit={(e) => { e.preventDefault(); onSubmit(); }}>
      <h3 id={head}>{mode === "add" ? M.add : M.editHead(name)}</h3>
      <Field label={M.name} hint={M.nameHint} error={errors.name}>
        {(id, d) => <input id={id} className="field mono" value={name} maxLength={64} {...MONO} aria-invalid={!!errors.name || undefined} aria-describedby={d} onChange={(e) => onName(e.target.value)} />}
      </Field>
      <div className="fld" role="group" aria-label={M.runs}>
        <span className="lb">{M.runs}</span>
        {showTarget
          ? <div className="scopes">
              {(["program", "url"] as const).map((k) => <button key={k} type="button" className="scope" aria-pressed={kind === k} onClick={() => onKind(k)}>{M.kind[k]}</button>)}
            </div>
          : <Saved label={M.saved[kind]} onReplace={() => onReplace?.("target")} />}
      </div>
      {showTarget && (kind === "program"
        ? <>
            <Field label={M.program} hint={M.programHint} error={errors.target}>
              {(id, d) => <input id={id} className="field mono" value={target} placeholder="/usr/local/bin/…" {...MONO} aria-invalid={!!errors.target || undefined} aria-describedby={d} onChange={(e) => onTarget(e.target.value)} />}
            </Field>
            <Field label={M.args} hint={M.argsHint}>
              {(id, d) => <textarea id={id} className="field mono" rows={2} value={args} {...MONO} aria-describedby={d} onChange={(e) => onArgs(e.target.value)} />}
            </Field>
          </>
        : <Field label={M.url} hint={M.urlHint} error={errors.target}>
            {(id, d) => <input id={id} className="field mono" type="url" value={target} placeholder="https://" {...MONO} aria-invalid={!!errors.target || undefined} aria-describedby={d} onChange={(e) => onTarget(e.target.value)} />}
          </Field>)}
      <div className="fld" role="group" aria-label={M.vars[kind]}>
        <span className="lb">{M.vars[kind]}</span>
        {saved?.vars.map((v) => <Saved key={v} label={v} onReplace={() => onReplace?.(v)} />)}
        {vars.map((v, i) => (
          <div className="kv" key={i}>
            <input className="field mono k" value={v.name} placeholder={M.varName} aria-label={M.varName} {...MONO} onChange={(e) => onVar(i, { ...v, name: e.target.value })} />
            <input className="field mono" type="password" value={v.value} placeholder={M.varValue} aria-label={M.varValue} {...MONO} onChange={(e) => onVar(i, { ...v, value: e.target.value })} />
            <button type="button" className="icon" aria-label={M.removeVar(v.name)} title={M.removeVar(v.name)} onClick={() => onRemoveVar(i)}>{X}</button>
          </div>
        ))}
        <button type="button" className="act quiet add-var" onClick={onAddVar}><Glyph name="plus" />{M.addVar[kind]}</button>
        <p className="hint">{saved?.vars.length ? M.savedHint : M.varsHint[kind]}</p>
      </div>
      {errors.form && <p className="field-err" role="alert">{say(errors.form)}</p>}
      <div className="form-bar">
        {onRemove && <button type="button" className="act danger" onClick={onRemove}>{M.removeServer}</button>}
        {(mode === "add" || canSubmit) && <p className="next">{M.next[kind]}</p>}
        <span className="btns">
          <button type="button" className="act quiet" onClick={onCancel}>{M.cancel}</button>
          <button type="submit" className="act" disabled={!canSubmit}>{mode === "add" ? M.addServer : M.save}</button>
        </span>
      </div>
    </form>
  );
};
