// The Bot settings page (S33 PR 8c). No Save button: each change goes to `bot_save` as it is made, one at a time, and Rust
// checks everything again. `bot_save` writes every field, so a field still being typed or refused goes with its saved value.
// The delete box asks for the bot's name; a delete that did not finish shows alone, with Try again.
import "./bots.css";
import "./botsettings.css";
import { type ReactNode, type RefObject, useEffect, useId, useRef, useState } from "react";
import { DRAG } from "../../app/titlebar.ts";
import { B } from "../../copy/bots.ts";
import { BS } from "../../copy/botsettings.ts";
import { N } from "../../copy/notes.ts";
import { T } from "../../copy/strings.ts";
import { Chevron } from "../../ui/icons.tsx";
import type { Api, ErrorPayload } from "../chat/chat.ts";
import { refusedWhy } from "../folder/folder.ts";
import { effortWord, LIST_CMD, type Model, readModels } from "../model-picker/modelpick.ts";
import { CLAUDE_MODELS } from "../model-picker/providers.ts";
import { BotAvatar, type BotColour } from "./BotAvatar.tsx";
import { CLAUDE_DEFAULT, CLOSE, NAME_MAX, refusal, ROLE_MAX } from "./BotCreate.tsx";
import type { Folder } from "./BotFolders.tsx";
import { BackButton } from "./BotsLook.tsx";
import { type Bot, DEFAULT_BOT, type Deletion } from "./listing.ts";
import { chars, Field, INSTRUCTIONS_MAX, RoleField } from "./NewBot.tsx";

const C = B.create;
type Engine = "codex" | "claude";
type Text = "name" | "role" | "instructions";
const TEXT: Text[] = ["name", "role", "instructions"];
type Values = { name: string; role: string; color: number; instructions: string; engine: string; model: string; effort: string; folder: string; mcp: string[] };
const valuesOf = (b: Bot): Values => ({ name: b.name, role: b.role, color: b.color, instructions: b.instructions ?? "", engine: b.engine ?? "", model: b.model ?? "", effort: b.effort ?? "", folder: b.folder ?? "", mcp: b.mcp ?? [] });
const long = (f: Text, value: string) =>
  f === "name" ? chars(value.trim()) > NAME_MAX && C.error.name_long
    : f === "role" ? chars(value.trim()) > ROLE_MAX && C.error.role_long
      : chars(value) > INSTRUCTIONS_MAX && C.error.instructions_long;

/** Where the bot is in the sidebar. `pin` and `move` undefined: the list offers neither now */
export type Place = {
  pinned: boolean; pinsFull: boolean; maxPins: number; pin?: (pinned: boolean) => Promise<boolean>;
  folders: Folder[]; in: string | null; move?: (folder: string | null) => Promise<unknown>;
};
/** Asked before the window leaves the page: saves what is typed; false: a field was refused and the page stays */
export type LeaveGuard = RefObject<(() => Promise<boolean>) | null>;

type Server = { name: string; status: string };
type Level = keyof typeof N.levels;
type Notes = { categories: { name: string; notes: number; shared: number }[]; levels: Record<string, Level>; unsafe: boolean };
const inside = (folder: string, of: string) => folder === of || folder.startsWith(`${of}/`);

export function BotSettings({ api, bot, bots, place, deletion, narrow, toolbar, behind, allowClaude, guard, onSaved, onMemory, onDelete, onClose }: {
  api: Api; bot: Bot; bots: Bot[]; place: Place; deletion?: Deletion; narrow: boolean; toolbar?: ReactNode; behind: boolean; allowClaude: boolean;
  guard: LeaveGuard; onSaved: (bot: Bot) => void; onMemory: () => void; onDelete: () => void; onClose: (showRing: boolean) => void;
}) {
  const id = useId();
  const root = useRef<HTMLElement>(null);
  const isDefault = bot.id === DEFAULT_BOT;
  const [draft, setDraft] = useState(() => valuesOf(bot));
  const draftRef = useRef(draft);
  draftRef.current = draft;
  const saved = useRef(valuesOf(bot));
  /** What refused a change, under its own row */
  const [errors, setErrors] = useState<Record<string, string | undefined>>({});
  const say = (key: string, message?: string) => setErrors((all) => (all[key] === message ? all : { ...all, [key]: message }));
  const [savedNote, setSavedNote] = useState(false);
  const [typing, setTyping] = useState(false);
  const [servers, setServers] = useState<Server[] | null>(null);
  const serversRef = useRef(servers);
  serversRef.current = servers;
  const [codex, setCodex] = useState<Model[]>([]);
  const [claude, setClaude] = useState<Model[]>([]);
  const [notes, setNotes] = useState<Notes | null>(null);

  const busy = !!deletion && "busy" in deletion;
  const unfinished = !busy && (!!bot.deleting || (!!deletion && "left" in deletion));
  const form = !isDefault && !unfinished && !bot.deleting;

  // ---- saving: one request at a time, in order ----
  const chain = useRef(Promise.resolve(true));
  const save = (change: Partial<Values>, key: string) => (chain.current = chain.current.then(async () => {
    const next = { ...saved.current, ...change };
    if (JSON.stringify(next) === JSON.stringify(saved.current)) {
      say(key);
      return true;
    }
    // a name the owner's list no longer has (settings.json edited by hand, I23) would refuse every save of this bot
    const on = serversRef.current;
    const mcp = on ? next.mcp.filter((name) => on.some((s) => s.name === name)) : next.mcp;
    try {
      const made = await api.invoke<Bot>("bot_save", { bot: bot.id, ...next, mcp });
      saved.current = valuesOf(made);
      say(key);
      say("folder");
      onSaved(made);
      return true;
    } catch (error) {
      const e = error as ErrorPayload | undefined;
      const folder = e?.kind === "folder_refused" || e?.kind === "folder_in_use";
      const kind = Object.values(refusal(e))[0]!;
      if (folder) say("folder", refusedWhy(e));
      if (key !== "folder" || !folder) say(key, kind === "failed" ? BS.failed : kind === "instructions_secret" ? BS.secretInstructions : C.error[kind]);
      return false;
    }
  }));
  /** A switch or a picker: shown at once, and back to the saved value when refused */
  const set = (change: Partial<Values>, key: string) => {
    setDraft((d) => ({ ...d, ...change }));
    void save(change, key).then((ok) => {
      if (!ok) setDraft((d) => ({ ...d, ...Object.fromEntries(Object.keys(change).map((k) => [k, saved.current[k as keyof Values]])) }));
    });
  };
  /** The text a save was last asked for, and its answer */
  const sent = useRef<Partial<Record<Text, { value: string; ok: Promise<boolean> }>>>(
    Object.fromEntries(TEXT.map((f) => [f, { value: saved.current[f], ok: Promise.resolve(true) }])));
  const commit = (f: Text, value = draftRef.current[f]): Promise<boolean> => {
    const last = sent.current[f];
    if (last?.value === value) return last.ok;
    if (long(f, value)) return Promise.resolve(false);
    const ok = save({ [f]: value }, f).then((done) => {
      if (!done) sent.current[f] = undefined;
      else if (f === "instructions") setSavedNote(true);
      else setDraft((d) => (d[f] === value ? { ...d, [f]: saved.current[f] } : d)); // as Rust kept it
      return done;
    });
    sent.current[f] = { value, ok };
    return ok;
  };
  const type = (f: Text, value: string) => {
    say(f);
    if (f === "instructions") setSavedNote(false);
    setDraft((d) => ({ ...d, [f]: value }));
  };
  // Instructions also save a second after the typing stops, so ⌘Q loses little
  useEffect(() => {
    if (!form) return;
    const timer = setTimeout(() => void commit("instructions"), 1000);
    return () => clearTimeout(timer);
  }, [draft.instructions]); // eslint-disable-line react-hooks/exhaustive-deps

  const flush = async () => {
    if (!form || busy) return true;
    const answers = await Promise.all(TEXT.map((f) => commit(f)));
    await chain.current;
    const bad = TEXT.find((_, i) => !answers[i]);
    if (bad) {
      setTyping(false);
      root.current?.querySelector<HTMLElement>(`[data-field="${bad}"] :is(input, textarea)`)?.focus();
    }
    return !bad;
  };
  useEffect(() => {
    guard.current = flush;
    return () => void (guard.current = null);
  });

  // ---- what the sections list ----
  useEffect(() => {
    root.current?.querySelector<HTMLElement>("[data-first]")?.focus();
  }, [unfinished]);
  useEffect(() => {
    if (!form) return;
    api.invoke<Server[]>("mcp_servers_list").then((list) => Array.isArray(list) && setServers(list), () => {});
    Promise.all([
      api.invoke<{ notes: { folder: string; shared: boolean }[] }>("note_list", {}),
      api.invoke<{ rules: { agent: string; kind: string; target: string; level: Level }[]; accessUnsafe?: boolean }>("access_get"),
    ]).then(([list, access]) => {
      const all = list?.notes ?? [];
      setNotes({
        categories: [...new Set(all.map((n) => n.folder).filter(Boolean))].sort().map((name) => {
          const held = all.filter((n) => inside(n.folder, name));
          return { name, notes: held.length, shared: held.filter((n) => n.shared).length };
        }),
        levels: Object.fromEntries((access?.rules ?? []).filter((r) => r.agent === bot.id && r.kind === "folder").map((r) => [r.target, r.level])),
        unsafe: !!access?.accessUnsafe,
      });
    }, () => {});
  }, [api, bot.id, form]);
  // each engine's list, asked when it is shown
  useEffect(() => {
    if (!form || (draft.engine !== "codex" && draft.engine !== "claude")) return;
    const engine = draft.engine;
    const keep = engine === "codex" ? setCodex : setClaude;
    api.invoke<{ models?: unknown } | null>(LIST_CMD[engine]).then((r) => keep(readModels(r?.models, engine)), () => {});
  }, [api, draft.engine, form]);

  const listed = draft.engine === "claude" ? claude : codex;
  const models = listed.length > 0 ? listed : draft.engine === "claude" ? CLAUDE_MODELS.map(([m, name]) => ({ id: m, name })) : [];
  const efforts = listed.find((m) => m.id === draft.model)?.efforts.map((e) => e.effort) ?? [];
  const colour = (draft.color >= 1 && draft.color <= 8 ? draft.color : 8) as BotColour;
  const used = chars(draft.instructions);
  const error = (key: string) => errors[key] && <p className="field-err" role="alert">{errors[key]}</p>;
  const level = (folder: string, to: Level) => {
    const before = notes!.levels[folder];
    const put = (v: Level | undefined) => setNotes((n) => n && { ...n, levels: { ...n.levels, [folder]: v ?? "never" } });
    put(to);
    say(`note:${folder}`);
    api.invoke("access_set", { agent: bot.id, kind: "folder", target: folder, level: to }).catch(() => {
      put(before);
      say(`note:${folder}`, BS.failed);
    });
  };
  const chooseFolder = () => {
    say("folder");
    api.invoke<string | null>("chat_choose_folder").then(
      (path) => path && set({ folder: path }, "folder"),
      (e: ErrorPayload) => say("folder", refusedWhy(e)),
    );
  };
  const short = draft.folder.replace(/^\/Users\/[^/]+/, "~");
  const cut = short.lastIndexOf("/");

  const inList = (place.pin || (place.move && place.folders.length > 0)) && (
    <>
      <h3>{BS.inList}</h3>
      {place.move && place.folders.length > 0 && (
        <Field label={BS.folder} error={errors.move}>
          {(fid) => (
            <span className="bot-select">
              <select id={fid} className="field" value={place.in ?? ""} onChange={(e) => {
                say("move");
                place.move!(e.target.value || null).catch(() => say("move", BS.failed));
              }}>
                <option value="">{B.unassigned}</option>
                {place.folders.map((f) => <option key={f.id} value={f.id}>{f.name}</option>)}
              </select>
              <Chevron to="down" />
            </span>
          )}
        </Field>
      )}
      {place.pin && (
        <div className="bot-line">
          <span className="t">{BS.pin}<small>{!place.pinned && place.pinsFull ? B.pinsFull(place.maxPins) : BS.pinNote(place.maxPins)}</small></span>
          <button type="button" className="sw" role="switch" aria-checked={place.pinned} aria-label={BS.pin} aria-disabled={(!place.pinned && place.pinsFull) || undefined} onClick={() => {
            if (!place.pinned && place.pinsFull) return;
            say("pin");
            void place.pin!(!place.pinned).then((ok) => ok || say("pin", BS.failed));
          }} />
          {error("pin")}
        </div>
      )}
    </>
  );

  return (
    <section ref={root} className="pane mem settings" inert={behind || undefined} aria-label={B.settings} onKeyDown={(e) => {
      // the Role list and the delete box answer their own Esc first
      if (e.key !== "Escape" || e.defaultPrevented || e.nativeEvent.isComposing) return;
      e.stopPropagation();
      onClose(true);
    }}>
      <header {...DRAG}>
        {toolbar}
        {narrow && <BackButton onBack={() => onClose(false)} />}
        <span className="chat-name">{B.settings}</span>
        {!narrow && <button type="button" className="icon memory-close" aria-label={BS.close} onClick={(e) => onClose(e.detail === 0)}>{CLOSE}</button>}
      </header>
      <main>
        <div className="col">
          <div className="new-bot bot-settings">
            <h2 tabIndex={-1} data-first={isDefault || undefined}><BotAvatar role={draft.role} colour={colour} size={36} /><span>{draft.name.trim() || bot.name}</span></h2>
            {isDefault && <>
              <p className="mem-lead">{BS.defaultLead}</p>
              <h3>{BS.identity}</h3>
              <div className="fld"><span className="lb">{C.role}</span><div className="v val">{bot.role}</div></div>
              {inList}
              <h3>{BS.notes}</h3>
              <p className="why">{BS.notesDefault}</p>
              <h3>{BS.memory}</h3>
              <button type="button" className="act quiet" onClick={onMemory}>{BS.openMemory}</button>
            </>}
            {form && <div inert={busy || undefined}>
              <p className="mem-lead">{BS.lead}</p>
              <h3>{BS.identity}</h3>
              <div className="fld" role="radiogroup" aria-labelledby={`${id}-c`}>
                <span className="lb" id={`${id}-c`}>{C.colour}</span>
                <div className="v">
                  <div className="bot-look">
                    <BotAvatar role={draft.role} colour={colour} size={56} />
                    <span className="swatches">
                      {C.colours.map((name, i) => <label key={name} title={name}><input type="radio" name={id} aria-label={name} checked={colour === i + 1} onChange={() => set({ color: i + 1 }, "color")} /><i data-colour={i + 1} /></label>)}
                    </span>
                  </div>
                  {error("color")}
                </div>
              </div>
              <div data-field="name" onBlur={() => void commit("name")}>
                <Field label={C.name} error={long("name", draft.name) || errors.name}>
                  {(fid, d) => <input id={fid} className="field" data-first value={draft.name} autoComplete="off" spellCheck={false} aria-invalid={!!(long("name", draft.name) || errors.name) || undefined} aria-describedby={d}
                    onChange={(e) => type("name", e.target.value)} onKeyDown={(e) => { if (e.key === "Enter" && !e.nativeEvent.isComposing) void commit("name"); }} />}
                </Field>
              </div>
              <div data-field="role" onBlur={(e) => { if (!e.currentTarget.contains(e.relatedTarget)) void commit("role"); }}
                onKeyDown={(e) => { if (e.key === "Enter" && !e.defaultPrevented && !e.nativeEvent.isComposing) void commit("role"); }}>
                <Field label={C.role} hint={C.roleHint} error={long("role", draft.role) || errors.role}>
                  {(fid, d) => <RoleField id={fid} describedBy={d} value={draft.role} colour={colour} invalid={!!(long("role", draft.role) || errors.role)}
                    onChange={(role) => type("role", role)} onPick={(role) => void commit("role", role)} />}
                </Field>
              </div>
              <div data-field="instructions" onFocus={() => setTyping(true)} onBlur={() => {
                setTyping(false);
                void commit("instructions");
              }}>
                <Field label={C.instructions} error={typing ? undefined : long("instructions", draft.instructions) || errors.instructions}
                  hint={<><span className="bot-saved" role="status">{savedNote ? BS.saved : ""}</span><span className={used > INSTRUCTIONS_MAX ? "used over" : "used"}>{C.used(used, INSTRUCTIONS_MAX)}</span></>}>
                  {(fid, d) => <textarea id={fid} className="field" rows={5} value={draft.instructions} placeholder={C.instructionsPlaceholder} aria-invalid={(!typing && !!errors.instructions) || used > INSTRUCTIONS_MAX || undefined} aria-describedby={d} onChange={(e) => type("instructions", e.target.value)} />}
                </Field>
              </div>

              {inList}

              <h3>{BS.engine}</h3>
              <p className="why">{BS.engineWhy(saved.current.name)}</p>
              <div className="fld">
                <span className="lb" id={`${id}-e`}>{C.engine}</span>
                <div className="v">
                  <span className="lvl" role="group" aria-labelledby={`${id}-e`}>
                    {(["codex", "claude"] as Engine[]).map((e) => <button key={e} type="button" aria-pressed={draft.engine === e} onClick={() => {
                      // a model belongs to its engine, a level to its model
                      if (draft.engine !== e) set({ engine: e, model: e === "claude" ? CLAUDE_DEFAULT : "", effort: "" }, "engine");
                    }}>{T.engine[e]}</button>)}
                  </span>
                  {error("engine")}
                </div>
              </div>
              <Field label={C.model} error={errors.model}>
                {(fid) => (
                  <span className="bot-select">
                    <select id={fid} className="field" value={draft.model} onChange={(e) => set({ model: e.target.value, effort: "" }, "model")}>
                      {(draft.engine !== "claude" || !draft.model) && <option value="">{C.lastModel}</option>}
                      {draft.model && !models.some((m) => m.id === draft.model) && <option value={draft.model}>{draft.model}</option>}
                      {models.map((m) => <option key={m.id} value={m.id}>{m.name}</option>)}
                    </select>
                    <Chevron to="down" />
                  </span>
                )}
              </Field>
              {efforts.length > 0 && (
                <div className="fld">
                  <span className="lb" id={`${id}-t`}>{C.thinking}</span>
                  <div className="v">
                    <span className="lvl" role="group" aria-labelledby={`${id}-t`}>
                      {efforts.map((e) => <button key={e} type="button" aria-pressed={draft.effort === e} onClick={() => set({ effort: e }, "effort")}>{effortWord(e)}</button>)}
                    </span>
                    {error("effort")}
                  </div>
                </div>
              )}

              <h3>{BS.notesAndFolder}</h3>
              {notes?.unsafe ? <p className="why">{N.accessUnsafe}</p> : notes && <>
                <p className="why">{BS.notesWhy} {BS.notesLater}</p>
                {notes.categories.length === 0 && <p className="why">{BS.notesNone}</p>}
                {notes.categories.map((c) => (
                  <div key={c.name} className="bot-line">
                    <span className="t">{c.name}<small>{BS.notesCount(c.notes, c.shared)}</small></span>
                    <span className="lvl" role="group" aria-label={c.name}>
                      {(Object.keys(N.levels) as Level[]).map((l) => <button key={l} type="button" aria-pressed={(notes.levels[c.name] ?? "never") === l} onClick={() => level(c.name, l)}>{N.levels[l]}</button>)}
                    </span>
                    {error(`note:${c.name}`)}
                  </div>
                ))}
              </>}
              <div className="bot-line">
                <span className="t">{BS.workFolder}
                  {draft.folder ? <small className="bot-path" title={draft.folder}><span>{short.slice(0, cut)}</span><span>{short.slice(cut)}</span></small> : <small>{BS.none}</small>}
                </span>
                <button type="button" className="act quiet" onClick={chooseFolder}>{draft.folder ? BS.change : BS.choose}</button>
                {draft.folder && <button type="button" className="act quiet" aria-label={BS.removeFolder} onClick={() => set({ folder: "" }, "folder")}>{BS.remove}</button>}
                {error("folder")}
              </div>

              {allowClaude && servers && <>
                <h3>{BS.mcp}</h3>
                <p className="why">{servers.length === 0 ? BS.mcpNone : draft.engine === "claude" ? BS.mcpClaude : BS.mcpCodex}</p>
                {servers.map((s) => {
                  const on = draft.mcp.includes(s.name);
                  const users = ["Default", ...bots.filter((b) => b.id !== DEFAULT_BOT && !b.deleting && (b.id === bot.id ? on : b.mcp?.includes(s.name))).map((b) => b.name)];
                  return (
                    <div key={s.name} className="bot-line">
                      <span className="t">{s.name}<small>{s.status === "off" ? BS.mcpOff : BS.usedBy(users)}</small></span>
                      <button type="button" className="sw" role="switch" aria-checked={on} aria-label={BS.use(s.name)}
                        onClick={() => set({ mcp: on ? draft.mcp.filter((n) => n !== s.name) : [...draft.mcp, s.name] }, `mcp:${s.name}`)} />
                      {error(`mcp:${s.name}`)}
                    </div>
                  );
                })}
              </>}
            </div>}
            {!isDefault && <DeleteBox api={api} bot={bot} folder={!!saved.current.folder} deletion={deletion} unfinished={unfinished} onDelete={onDelete} onClose={onClose} />}
          </div>
        </div>
      </main>
    </section>
  );
}

/** The foot of the page: Delete bot…, then the box that asks for the name; alone on the page while a delete is not finished */
function DeleteBox({ api, bot, folder, deletion, unfinished, onDelete, onClose }: {
  api: Api; bot: Bot; folder: boolean; deletion?: Deletion; unfinished: boolean; onDelete: () => void; onClose: (showRing: boolean) => void;
}) {
  const id = useId();
  const busy = !!deletion && "busy" in deletion;
  const [asking, setAsking] = useState(false);
  const [typed, setTyped] = useState("");
  /** Every chat of the bot, archived ones too; undefined: not counted, or not all of them */
  const [count, setCount] = useState<number>();
  const opener = useRef<HTMLButtonElement>(null);
  const reopen = useRef(false);
  useEffect(() => {
    if (!asking && reopen.current) opener.current?.focus();
    reopen.current = false;
  }, [asking]);
  const ask = () => {
    setAsking(true);
    setTyped("");
    setCount(undefined);
    Promise.all([false, true].map((archived) => api.invoke<{ total: number; partial?: boolean }>("bot_chats", { bot: bot.id, archived }))).then(
      (pages) => pages.every((p) => !p.partial && typeof p.total === "number") && setCount(pages[0]!.total + pages[1]!.total),
      () => {},
    );
  };
  const keep = () => {
    reopen.current = true;
    setAsking(false);
  };

  if (unfinished) {
    const left = deletion && "left" in deletion ? deletion : null;
    return (
      <div className="bot-ask" role="alertdialog" aria-labelledby={`${id}-t`} aria-describedby={`${id}-d`}>
        <b id={`${id}-t`}>{BS.unfinishedTitle}</b>
        <p id={`${id}-d`}>{left ? BS.left(left.left, left.why) : BS.unfinished}{left?.why.includes("not_listed") && ` ${BS.codexPart}`}</p>
        <div>
          <button type="button" className="act quiet" data-first autoFocus onClick={(e) => onClose(e.detail === 0)}>{BS.close}</button>
          <button type="button" className="act danger" onClick={onDelete}>{BS.retry}</button>
        </div>
      </div>
    );
  }
  if (!asking && !busy) {
    return (
      <div className="bot-delete">
        <span>{BS.deleteLead}</span>
        <button type="button" ref={opener} className="act danger" onClick={ask}>{BS.deleteOpen}</button>
      </div>
    );
  }
  const named = typed.trim() === bot.name;
  return (
    <div className="bot-ask" data-chat-action role="alertdialog" aria-labelledby={`${id}-t`} aria-describedby={`${id}-d`} onKeyDown={(e) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopPropagation();
      if (!busy) keep();
    }}>
      <b id={`${id}-t`}>{BS.ask(bot.name)} <span className="bot-tag">{bot.role}</span></b>
      <p id={`${id}-d`}>{BS.askText(count, folder)}</p>
      <label htmlFor={`${id}-n`}>{BS.typeName(bot.name)}</label>
      <input id={`${id}-n`} className="field" value={typed} readOnly={busy} autoComplete="off" spellCheck={false} onChange={(e) => setTyped(e.target.value)} />
      {deletion && "failed" in deletion && <p className="field-err" role="alert">{BS.nothingChanged}</p>}
      <div>
        {!busy && <button type="button" className="act quiet" autoFocus onClick={keep}>{BS.cancel}</button>}
        <button type="button" className="act danger" disabled={busy || !named} onClick={onDelete}>{busy ? BS.deleting : BS.delete(count)}</button>
      </div>
    </div>
  );
}
