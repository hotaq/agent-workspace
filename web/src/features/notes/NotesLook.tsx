// S18 L3: how the Notes page looks (docs/design/S18-sidebar-memory/spec.md §3; the owner saw notes-new-1200 and
// notes-access-1200). Display only, like ClaudeLook: every piece takes props and calls back; no state, no invoke, no
// timers. Dev 2 wires it in NotesPage.tsx. A button shows only when its callback is given, so none stands without a
// feature. The look is the "S18 notes" part of app.css (tokens only); every word is copy/notes.ts.
import { useEffect, useId, useRef, type ReactNode } from "react";
import { T } from "../../copy/strings.ts";
import { N } from "../../copy/notes.ts";
import { BS } from "../../copy/botsettings.ts";
import { RANK } from "./level.ts";
import { Chevron, type Engine, EngineIcon, ErrGlyph, Glyph } from "../../ui/icons.tsx";

/** The shapes note_* returns (Dev 2, camelCase) */
export type Level = "always" | "relevant" | "never";
export type Summary = { id: string; folder: string; title: string; tags: string[]; size: number; rev: string };
export type Bot = { agent: string; label: string };
export type Seen = { agent: string; level: Level };
export type Hit = { note: Summary; snippet: string };
/** The field of a refused note (`why` of the error); the name only */
export type NoteField = "folder" | "title" | "tags" | "text";
export type NoteError = { kind: string; message: string; field?: NoteField };

// words: copy/notes.ts
const LEVELS: Level[] = ["always", "relevant", "never"];
/** 943 → "0.9 KB": every size on the page */
export const kb = (bytes: number) => `${(bytes / 1024).toFixed(1)} KB`;
/** The field the owner fixes (the words go under it): these two kinds always have the same one, a refusal says its own */
const fieldOf = (e: NoteError): NoteField | undefined => e.kind === "note_duplicate_title" ? "title" : e.kind === "note_too_big" ? "text" : e.field;
/** Fixed words for an error kind, never the raw message */
const say = (e: NoteError) => (e.field && N.fieldError[e.kind]?.[e.field]) ?? N.error[e.kind] ?? N.error.note_io;
/** The first `find` in `text` underlined (a backlink's snippet, a picker row) */
const marked = (text: string, find: string) => {
  const i = find ? text.toLowerCase().indexOf(find.toLowerCase()) : -1;
  return i < 0 ? text : <>{text.slice(0, i)}<mark>{text.slice(i, i + find.length)}</mark>{text.slice(i + find.length)}</>;
};

/** Under the header: the list beside the open note. Narrow (≤560 px) shows one of them; `show` says which */
export const NotesSplit = ({ show, list, children }: { show: "list" | "note"; list: ReactNode; children: ReactNode }) => (
  <div className="notes-split" data-show={show}>
    <nav className="nl" aria-label={N.page}>{list}</nav>
    <div className="nv"><div className="in">{children}</div></div>
  </div>
);

/** The list: search, then each category's notes; `hits` (a search) replaces the categories, [] says nothing matched */
export const NoteList = ({ folders, total, current, query, hits, plain, onQuery, onOpen, onNew, onFolder }: {
  /** `total`: left out when the count is not known (nothing listed because the folder can't be seen) */
  folders: [string, Summary[]][]; total?: number; current?: string; query: string; hits?: Hit[] | null;
  /** the group that is not a category (notes at the top of the folder): no "who sees" button */
  plain?: string;
  onQuery: (q: string) => void; onOpen: (id: string, keyboard: boolean) => void; onNew?: () => void; onFolder?: (folder: string, keyboard: boolean) => void;
}) => (
  <>
    <div className="tools">
      <label className="search">
        <Glyph name="search" />
        <input type="search" value={query} placeholder={N.search} aria-label={N.search} onChange={(e) => onQuery(e.target.value)} />
      </label>
      {onNew && <button type="button" className="icon" aria-label={N.newNote} title={N.newNote} onClick={onNew}><Glyph name="plus" /></button>}
    </div>
    {hits
      ? hits.length
        ? <ul aria-label={N.search}>{hits.map((h) => (
            <li key={h.note.id}><button type="button" className="nrow hit" data-note={h.note.id} aria-current={h.note.id === current || undefined} onClick={(e) => onOpen(h.note.id, e.detail === 0)}>
              <span className="t">{h.note.title}</span><small>{marked(h.snippet, query)}</small>
            </button></li>
          ))}</ul>
        : <p className="nl-note" role="status">{N.noMatch(query)}</p>
      : folders.map(([name, notes]) => (
          <section key={name} aria-label={name}>
            <h3 className="cat">
              <span className="g-name">{name}</span>
              {onFolder && name !== plain && <button type="button" className="icon" aria-label={N.whoSees(name)} title={N.whoSees(name)} onClick={(e) => onFolder(name, e.detail === 0)}><Glyph name="more" /></button>}
            </h3>
            <ul>{notes.map((n) => (
              <li key={n.id}><button type="button" className="nrow" data-note={n.id} aria-current={n.id === current || undefined} onClick={(e) => onOpen(n.id, e.detail === 0)}>
                <span className="t">{n.title}</span><span className="end">{kb(n.size)}</span>
              </button></li>
            ))}</ul>
          </section>
        ))}
    {!hits && total !== undefined && <p className="nl-note">{N.count(total)}</p>}
  </>
);

/** Back to the list: shown on a narrow window only, where the list is hidden */
type OnBack = (keyboard: boolean) => void;
const Back = ({ onBack }: { onBack?: OnBack }) =>
  onBack ? <button type="button" className="icon back" aria-label={N.back} title={N.back} onClick={(e) => onBack(e.detail === 0)}><Chevron to="right" /></button> : null;

/** Where the open note is ("demo-app › editing"), with Back on a narrow window */
export const NoteCrumb = ({ folder, where, onBack }: { folder: string; where: string; onBack?: OnBack }) => (
  <div className="crumb"><Back onBack={onBack} /><span>{folder}</span><Chevron to="right" /><span>{where}</span></div>
);

/** Above a note: where it is, its title, and what the owner can do with it. `menu` is open under More when given */
export const NoteHead = ({ folder, where, title, onBack, onEdit, onAccess, onMore, menu }: {
  folder: string; where: string; title: string; onBack?: OnBack; onEdit?: () => void; onAccess?: (keyboard: boolean) => void;
  onMore?: () => void; menu?: ReactNode;
}) => (
  <>
    <NoteCrumb folder={folder} where={where} onBack={onBack} />
    <h2>{title}</h2>
    {(onEdit || onAccess || onMore) && <div className="note-acts">
      {onEdit && <button type="button" className="act quiet" onClick={onEdit}>{N.edit}</button>}
      {onAccess && <button type="button" className="act quiet" onClick={(e) => onAccess(e.detail === 0)}>{N.whoSeesIt}</button>}
      <span className="grow" />
      {onMore && <button type="button" className="icon" aria-label={N.more} title={N.more} aria-haspopup="menu" aria-expanded={!!menu} onClick={onMore}><Glyph name="more" /></button>}
      {menu}
    </div>}
  </>
);

/** More's menu: Stop sharing (a shared note only) and Delete this round (moving a note waits for link rewriting) */
export const NoteMenu = ({ onDelete, onUnshare }: { onDelete: () => void; onUnshare?: () => void }) => (
  <div className="menu" role="menu" aria-label={N.more}>
    {onUnshare && <button type="button" className="mi" role="menuitem" onClick={onUnshare}>{N.unshare}</button>}
    <button type="button" className="mi bad" role="menuitem" onClick={onDelete}>{N.delete}</button>
  </div>
);

/** After Delete: the note's text is kept until the page closes, so Undo puts it back; Back (narrow window) returns to the list */
export const NoteDeleted = ({ title, onUndo, onBack }: { title: string; onUndo?: () => void; onBack?: OnBack }) => (
  <p className="note-gone" role="status"><Back onBack={onBack} />{N.deleted(title)}{onUndo && <button type="button" className="act quiet" onClick={onUndo}>{N.undo}</button>}</p>
);

/** A shared note: which bots read it and how; the rest in one dim chip */
export const SeenBy = ({ seen, bots }: { seen: Seen[]; bots: Bot[] }) => {
  const on = seen.filter((s) => s.level !== "never");
  const off = bots.filter((b) => !on.some((s) => s.agent === b.agent));
  const name = (agent: string) => bots.find((b) => b.agent === agent)?.label ?? agent;
  return (
    <div className="seen">
      <span>{N.seenBy}</span>
      {on.map((s) => <span key={s.agent} className="chip">{name(s.agent)} · {N.level[s.level]}</span>)}
      {off.length > 0 && <span className="chip dim">{N.notSeen(off.map((b) => b.label).join(", "))}</span>}
    </div>
  );
};

/** A note no bot sees yet (deny by default, owner 2026-12-11). `who`: its category's bots, said after the reason */
export const UnsharedBanner = ({ who, onChoose }: { who?: string; onChoose?: (keyboard: boolean) => void }) => (
  <div className="note-banner" role="status">
    <p><b>{N.unshared.title}</b> {N.unshared.body}{who && ` ${who}`}</p>
    {onChoose && <button type="button" className="act" onClick={(e) => onChoose(e.detail === 0)}>{N.unshared.choose}</button>}
  </div>
);

/** The note's text as Dev 2's safe Markdown renders it (B9) */
export const NoteBody = ({ children }: { children: ReactNode }) => <div className="note-body md">{children}</div>;

/** [[A link]] in a note: opens the note, or says it isn't written yet (Create when given) */
export const WikiLink = ({ title, missing, onOpen, onCreate }: { title: string; missing?: boolean; onOpen?: (keyboard: boolean) => void; onCreate?: () => void }) =>
  missing
    ? <><span className="wl missing" title={N.missing}>{title}</span>{onCreate && <button type="button" className="act quiet inline" onClick={onCreate}>{N.create}</button>}</>
    : <button type="button" className="wl" onClick={(e) => onOpen?.(e.detail === 0)}>{title}</button>;

/** B9: a link that runs code: its text, crossed out, and why it can't open */
export const UnsafeLink = ({ text }: { text: string }) => <><span className="unsafe">{text}</span><span className="why-tag">{N.unsafeLink}</span></>;

/** B9: a web link asks before it leaves the app: the address, then Open or Cancel */
export const LinkConfirm = ({ url, onOpen, onCancel }: { url: string; onOpen: () => void; onCancel: () => void }) => (
  <div className="note-banner" role="status">
    <p>{N.openAsk(url)}</p>
    <button type="button" className="act quiet" onClick={onCancel}>{N.cancel}</button>
    <button type="button" className="act" onClick={onOpen}>{N.open}</button>
  </div>
);

/** B9: an image from the web, not loaded; the address says which */
export const BlockedImage = ({ src }: { src: string }) => <span className="blocked" role="note"><Glyph name="image" />{N.blockedImage(src)}</span>;

/** Notes that link here, then notes that only say this title */
export const Backlinks = ({ title, linked, mentions, onOpen }: { title: string; linked: Hit[]; mentions: Hit[]; onOpen: (id: string, keyboard: boolean) => void }) => {
  const list = (hits: Hit[]) => <ul>{hits.map((h) => (
    <li key={h.note.id}><button type="button" className="bl" onClick={(e) => onOpen(h.note.id, e.detail === 0)}><b>{h.note.title}</b><span>{marked(h.snippet, title)}</span></button></li>
  ))}</ul>;
  return <>
    {linked.length > 0 && <section className="sec"><h3>{N.linkedFrom(linked.length)}</h3>{list(linked)}</section>}
    {mentions.length > 0 && <section className="sec"><h3>{N.mentions}</h3>{list(mentions)}</section>}
  </>;
};

/** Writing a note. `error`: the last save's kind; a field kind is said under its field, any other in a banner that
 *  says the text is kept (Try again when `onRetry` is given: not for a conflict). `picker`: the open LinkPicker */
export const NoteEditor = ({ folder, folders, title, text, size, error, saving, picker, full, stale, onFolder, onTitle, onText, onCancel, onSave, onRetry, onDiscard }: {
  /** a new note's category (the field shows only when `onFolder` is given); `folders`: the categories there are */
  folder?: string; folders?: string[]; onFolder?: (v: string) => void;
  title: string; text: string; size: number; error?: NoteError | null; saving?: boolean; picker?: ReactNode;
  onTitle: (v: string) => void; onText: (v: string) => void; onCancel: () => void; onSave: () => void; onRetry?: () => void;
  /** the shelf is full, so leaving is refused: the line that says so, with a way out (`onDiscard`: drop this draft's changes and leave) */
  full?: string; onDiscard?: () => void;
  /** Edit found a draft for an older version of this note (the editor holds the new one): the banner over the title (#183 I4,
   *  docs/design/S18-notes-stale-draft). After a good copy Copy goes; after a failed one both stay */
  stale?: { state: "found" | "copied" | "failed"; onCopy: () => void; onDiscard: () => void };
}) => {
  const id = useId();
  const field = error ? fieldOf(error) : undefined;
  // no box for tags, and none for the category of a note that has one: the banner says it
  const marked = field === "tags" || (field === "folder" && !onFolder) ? undefined : field;
  const folderRef = useRef<HTMLInputElement>(null);
  const titleRef = useRef<HTMLInputElement>(null);
  const textRef = useRef<HTMLTextAreaElement>(null);
  // each refused Save is a new `error`: focus goes to the box that has to change
  useEffect(() => {
    if (marked) ({ folder: folderRef, title: titleRef, text: textRef })[marked].current?.focus();
  }, [error]);
  const bad = (f: NoteField) => (marked === f ? { "aria-invalid": true, "aria-describedby": `${id}e` } : {});
  const under = (f: NoteField) => marked === f && <p className="field-err" id={`${id}e`} role="alert">{say(error!)}</p>;
  return (
    <>
      {onFolder && <>
        <input ref={folderRef} className="ed-folder" value={folder ?? ""} list={`${id}f`} placeholder={N.folderField} aria-label={N.folderField} {...bad("folder")} onChange={(e) => onFolder(e.target.value)} />
        <datalist id={`${id}f`}>{(folders ?? []).map((f) => <option key={f} value={f} />)}</datalist>
        {under("folder")}
      </>}
      {stale && (
        <div className="note-banner stale" role="status">
          {stale.state === "found"
            ? <p><b>{N.stale.title}</b> {N.stale.body}</p>
            : <p>{stale.state === "copied" ? N.stale.copied : N.stale.copyFailed}</p>}
          <div className="note-btns">
            {stale.state !== "copied" && <button type="button" className="act" onClick={stale.onCopy}>{N.stale.copy}</button>}
            <button type="button" className="act quiet" onClick={stale.onDiscard}>{N.stale.discard}</button>
          </div>
        </div>
      )}
      <input ref={titleRef} className="ed-title" value={title} placeholder={N.titleField} aria-label={N.titleField} {...bad("title")} onChange={(e) => onTitle(e.target.value)} />
      {under("title")}
      <div className="edw">
        <textarea ref={textRef} className="ed" value={text} aria-label={N.textField} {...bad("text")} onChange={(e) => onText(e.target.value)} />
        {picker}
      </div>
      {under("text")}
      {error && !marked && (
        <div className="note-banner bad" role="alert">
          <p><b>{N.couldntSave}</b> {say(error)} {N.kept}</p>
          {onRetry && <button type="button" className="act quiet" onClick={onRetry}>{N.tryAgain}</button>}
        </div>
      )}
      {full && (
        <div className="note-banner bad" role="alert">
          <p>{full}</p>
          {onDiscard && <button type="button" className="act quiet" onClick={onDiscard}>{N.discardChanges}</button>}
        </div>
      )}
      <div className="bar2">
        <span className="count">{N.hint(kb(size))}</span>
        <button type="button" className="act quiet" onClick={onCancel}>{N.cancel}</button>
        <button type="button" className="act" aria-disabled={saving || undefined} onClick={onSave}>{saving ? N.saving : N.save}</button>
      </div>
    </>
  );
};

/** After "[[": notes whose title has `query`, then New note (when given). `active`: the row the arrow keys are on */
export const LinkPicker = ({ query, items, active, onPick, onNew }: {
  query: string; items: Summary[]; active: number; onPick: (n: Summary) => void; onNew?: () => void;
}) => (
  <div className="menu link-pick" role="listbox" aria-label={N.pickLabel}>
    <div className="menu-label" aria-hidden="true">{N.pickLabel}</div>
    {items.map((n, i) => (
      <button key={n.id} type="button" className="mi" role="option" tabIndex={-1} aria-selected={i === active} onClick={() => onPick(n)}>
        <span className="t">{marked(n.title, query)}</span><small>{n.folder}</small>
      </button>
    ))}
    {onNew && <>
      {items.length > 0 && <hr />}
      <button type="button" className="mi" role="option" tabIndex={-1} aria-selected={active === items.length} onClick={onNew}><Glyph name="plus" /><span className="t">{N.pickNew(query)}</span></button>
    </>}
    <p className="pick-keys">{N.pickKeys}</p>
  </div>
);

/** Who sees a category: one row per bot with Always / When relevant / Never. `sent`: what each bot gets per chat */
export const AccessView = ({ folder, count, size, bots, levels, above, sent, onLevel, onBack }: {
  folder: string; count: number; size: number; bots: Bot[]; levels: Record<string, Level>; sent?: Record<string, string>;
  /** per bot, what a category above already gives and which one: nothing lower can be chosen here */
  above?: Record<string, { floor: Level; from?: string }>;
  onLevel: (agent: string, level: Level) => void; onBack?: OnBack;
}) => (
  <>
    <div className="crumb"><Back onBack={onBack} /><span>{N.category}</span></div>
    <h2>{N.whoSees(folder)}</h2>
    <p className="lead">{N.folderLead(count, kb(size))}</p>
    <table className="tbl">
      <thead><tr><th>{N.colBot}</th><th>{N.colSees}</th>{sent && <th className="sent">{N.colSent}</th>}</tr></thead>
      <tbody>{bots.map((b) => {
        const now = levels[b.agent] ?? "never";
        const { floor = "never", from } = above?.[b.agent] ?? {};
        return (
          <tr key={b.agent}>
            <td>{b.label}{from && <small id={`above-${b.agent}`}>{BS.notesFrom(N.levels[floor], from, now !== floor)}</small>}</td>
            <td><span className="lvl" role="group" aria-label={N.levelLabel(b.label)} aria-describedby={from && `above-${b.agent}`}>
              {LEVELS.map((l) => <button key={l} type="button" aria-pressed={l === now} disabled={RANK[l] < RANK[floor]} onClick={() => onLevel(b.agent, l)}>{N.levels[l]}</button>)}
            </span></td>
            {sent && <td className="sent">{sent[b.agent] ?? "—"}</td>}
          </tr>
        );
      })}</tbody>
    </table>
    <p className="lead">{N.levelsHelp}</p>
    <p className="lead" data-copy-kept>{N.copyKept}</p>
  </>
);

/** No notes at all: the page says what notes are for */
export const NotesEmpty = ({ onNew, note }: { onNew?: () => void; note?: string }) => (
  <div className="notes-empty">
    <h2>{N.emptyTitle}</h2>
    <p>{N.emptyBody}</p>
    {note && <p role="status">{note}</p>}
    {onNew && <button type="button" className="act" onClick={onNew}><Glyph name="plus" />{N.newNote}</button>}
  </div>
);

/** The notes couldn't be read */
export const NotesLoadError = ({ onRetry, why }: { onRetry?: () => void; why?: string }) => (
  <div className="notes-empty">
    <div className="err" role="alert">
      <h2><ErrGlyph />{N.loadFailed}</h2>
      <p>{why ?? N.loadFailedBody}</p>
      {onRetry && <button type="button" className="act quiet" onClick={onRetry}>{N.tryAgain}</button>}
    </div>
  </div>
);

/** B8: a note the model asks to write, saved only after Accept. The look only: not wired until L2 */
export const NoteSuggestCard = ({ engine, folder, text, size, onDismiss, onEdit, onAccept }: {
  engine: Engine; folder: string; text: string; size: number; onDismiss?: () => void; onEdit?: () => void; onAccept?: () => void;
}) => (
  <div className="ask-card" data-kind="note" role="group" aria-label={N.suggest.title(T.engine[engine])}>
    <h2><EngineIcon engine={engine} />{N.suggest.title(T.engine[engine])}</h2>
    <p className="why">{N.suggest.meta(folder, kb(size))}</p>
    <div className="ask-raw"><pre>{text}</pre></div>
    <div className="ask-btns">
      <span className="own">{N.suggest.own}</span>
      {onDismiss && <button type="button" className="act quiet" onClick={onDismiss}>{N.suggest.dismiss}</button>}
      {onEdit && <button type="button" className="act quiet" onClick={onEdit}>{N.suggest.edit}</button>}
      {onAccept && <button type="button" className="act" onClick={onAccept}>{N.suggest.accept}</button>}
    </div>
  </div>
);
