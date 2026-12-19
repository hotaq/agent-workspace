// S11 PR 3: the card for a note Codex suggests (S26 PR 2: or Claude: the same card, and it names the engine; Security I27) (docs/design/S11-memory/spec.md, "Suggestion card"; Security #87 block 2).
// It is the S10 card (.ask-card). Dismiss is first, the default, focused when the card comes (unless you are typing in
// the box) with its ring after a key (focusWithDeferredRing), and Esc. Nothing is saved unless you press Accept or
// Save note; Rust checks the size and secrets again and saves into the chat's own scope (the screen sends no scope).
// Errors are role="alert" and Dismiss always works.
import { useEffect, useId, useRef, useState } from "react";
import { T } from "../../copy/strings.ts";
import { Glyph } from "../../ui/icons.tsx";
import { type ErrorPayload } from "../chat/chat.ts";
import { focusWithDeferredRing } from "../../ui/focus.ts";

export const SUGGESTION = "chat://suggestion";

/** `chat://suggestion`: one note Codex or Claude proposes; `folder` is a folder chat's folder name (absent: all chats) */
export type Suggestion = { chat: string; turn: number; suggestionId: string; text: string; folder?: string; model?: boolean };

/** What a save gave back: the memory Rust kept (S28: the model's All-chats card needs its id for Undo) */
export type Kept = { id?: string; text?: string };

/** How a card ended: the line it leaves */
export type SuggestionEnd = "saved" | "dismissed" | "gone";

export const NOTE_CHARS = 500;
/** Characters as Rust counts them (Unicode scalar values), not UTF-16 units */
export const chars = (text: string) => Array.from(text).length;

type Problem = { kind: "secret" | "full" | "failed"; text: string };

/** The card's error line for a refused save (never the note's text: Rust never echoes it either) */
export function problemOf(e: ErrorPayload | undefined, scope: string): Problem {
  const kind = e?.kind ?? "internal";
  if (kind === "secret_detected") return { kind: "secret", text: T.memo.secret };
  if (kind === "memory_full") return { kind: "full", text: T.memo.full(scope) };
  if (kind === "memory_store_full") return { kind: "full", text: T.memo.storeFull }; // no dead Try again (UX/UI #94)
  return { kind: "failed", text: T.memo.failed(T.memo.reason[kind] ?? T.memo.reason.other) };
}

export function SuggestCard({ s, engine, more, focus, onSave, onEnd }: {
  s: Suggestion;
  /** Who suggested it: the card says so, then shows the whole note and where it goes (Accept is the only guard) */
  engine: "codex" | "claude";
  more: number;
  focus: boolean;
  /** Accept (no text) or Save note (the edited text): resolves once saved, rejects with Rust's error */
  onSave: (text?: string) => Promise<unknown>;
  onEnd: (how: SuggestionEnd) => void;
}) {
  const id = useId();
  const dismiss = useRef<HTMLButtonElement>(null);
  const field = useRef<HTMLTextAreaElement>(null);
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(s.text);
  const [problem, setProblem] = useState<Problem | null>(null);
  const [busy, setBusy] = useState(false);
  const scope = s.folder ?? T.memo.allChats;
  useEffect(() => {
    const btn = dismiss.current;
    if (!focus || !btn) return;
    // `focus` only while the chat follows its end (FLOW 6): into view first, above the box (Tester #94, 3). Reading
    // further up, the card just comes: no scroll, no focus move, until you go to it
    btn.closest(".ask-card")?.scrollIntoView?.({ block: "nearest" });
    btn.scrollIntoView?.({ block: "nearest" });
    return focusWithDeferredRing(btn);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps -- once, when the card comes (one card per key)
  useEffect(() => {
    if (editing) field.current?.focus();
  }, [editing]);

  const save = (text?: string) => {
    if (busy) return;
    setBusy(true);
    onSave(text).then(
      () => onEnd("saved"),
      (e: ErrorPayload | undefined) => {
        setBusy(false);
        if (e?.kind === "suggestion_gone") return onEnd("gone"); // expired (Stop, the chat released): nothing to save
        setProblem(problemOf(e, scope));
      },
    );
  };
  const n = chars(draft);
  const canSave = draft.trim() !== "" && n <= NOTE_CHARS;
  // While a save is in flight nothing else may end the card: its line must say what Rust did (Tester #94, 4). The
  // buttons stay focusable (aria-disabled), so focus is still in the card when the save ends and moves on from there.
  const off = busy || undefined;
  const dismissNow = () => !busy && onEnd("dismissed");
  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key !== "Escape" || e.nativeEvent.isComposing) return;
    e.preventDefault(); // Esc = Dismiss (and not Stop: the chat's own Esc skips a handled key)
    e.stopPropagation();
    dismissNow();
  };
  const err = problem && <p className="field-err" role="alert">{problem.text}</p>;
  return (
    <div className="ask-card" role="alertdialog" aria-labelledby={`${id}h`} aria-describedby={`${id}d`} data-kind="memo" data-testid="suggest-card" onKeyDown={onKeyDown}>
      <h2 id={`${id}h`}>
        <Glyph name="note" />
        <span>{s.folder ? T.memo.title(s.folder) : T.memo.titleAll}</span>
      </h2>
      <div id={`${id}d`}>
        {editing ? (
          <>
            <textarea
              ref={field}
              className="field"
              rows={2}
              aria-label={T.memo.field}
              aria-invalid={problem?.kind === "secret" || n > NOTE_CHARS || undefined}
              aria-describedby={`${id}c`}
              value={draft}
              onChange={(e) => {
                setDraft(e.target.value);
                if (problem?.kind === "secret") setProblem(null); // the red line goes once you change the text
              }}
            />
            {err}
            <p className="ask-count" id={`${id}c`}>{T.memo.count(n)}</p>
          </>
        ) : (
          <>
            <p className="why">
              {T.memo.suggests(T.engine[engine])}
              <q>{s.text}</q>
            </p>
            {err}
          </>
        )}
      </div>
      <div className="ask-btns">
        <button ref={dismiss} className="act" type="button" aria-disabled={off} onClick={dismissNow}>{T.memo.dismiss}</button>
        {editing ? (
          <button className="act quiet" type="button" aria-disabled={off} disabled={!canSave} onClick={() => save(draft)}>{T.memo.save}</button>
        ) : (
          <>
            <button className="act quiet" type="button" aria-disabled={off} onClick={() => { if (busy) return; setEditing(true); setProblem(null); }}>{T.memo.edit}</button>
            <button className="act quiet" type="button" aria-disabled={off} disabled={problem?.kind === "full"} onClick={() => save()}>
              {problem?.kind === "failed" ? T.memo.tryAgain : T.memo.accept}
            </button>
          </>
        )}
      </div>
      <p className="ask-note">{s.folder ? T.memo.note(s.folder) : T.memo.noteAll}</p>
      {more > 0 && <p className="ask-more">{T.memo.more(more)}</p>}
    </div>
  );
}

/** S28 PR 4: the card of the model's save for all chats (`s.model`). Cancel is the default and has focus (Accept is never the default);
 *  Esc cancels. No Edit: what Accept saves is the text Thoth kept, never one from the screen. Rust checks it again. */
export function AllChatsCard({ s, engine, noFolder, more, focus, onSave, onEnd }: {
  s: Suggestion;
  engine: "codex" | "claude";
  /** The chat has no folder: the note says why every save there is asked */
  noFolder: boolean;
  more: number;
  focus: boolean;
  onSave: () => Promise<unknown>;
  onEnd: (how: SuggestionEnd, kept?: Kept) => void;
}) {
  const id = useId();
  const cancel = useRef<HTMLButtonElement>(null);
  const [problem, setProblem] = useState<Problem | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    const btn = cancel.current;
    if (!focus || !btn) return;
    btn.closest(".ask-card")?.scrollIntoView?.({ block: "nearest" });
    btn.scrollIntoView?.({ block: "nearest" });
    return focusWithDeferredRing(btn);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps -- once, when the card comes
  const save = () => {
    if (busy) return;
    setBusy(true);
    onSave().then(
      (kept) => onEnd("saved", (kept ?? undefined) as Kept | undefined),
      (e: ErrorPayload | undefined) => {
        setBusy(false);
        if (e?.kind === "suggestion_gone") return onEnd("gone");
        setProblem(problemOf(e, T.memo.allChats));
      },
    );
  };
  const cancelNow = () => !busy && onEnd("dismissed");
  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key !== "Escape" || e.nativeEvent.isComposing) return;
    e.preventDefault();
    e.stopPropagation();
    cancelNow();
  };
  const A = T.memo.all;
  const off = busy || undefined;
  return (
    <div className="ask-card" role="alertdialog" aria-labelledby={`${id}h`} aria-describedby={`${id}d`} data-kind="memo" data-testid="suggest-card" onKeyDown={onKeyDown}>
      <h2 id={`${id}h`}>
        <Glyph name="note" />
        <span>{A.title}</span>
      </h2>
      <div id={`${id}d`}>
        <p className="why">{A.wants(T.engine[engine])}<q>{s.text}</q></p>
        {problem && <p className="field-err" role="alert">{problem.text}</p>}
      </div>
      <div className="ask-foot">
        <div className="ask-btns">
          <button ref={cancel} className="act quiet" type="button" aria-disabled={off} onClick={cancelNow}>{A.cancel}<kbd>Esc</kbd></button>
          <button className="act quiet" type="button" aria-disabled={off} disabled={problem?.kind === "full"} onClick={save}>{problem?.kind === "failed" ? T.memo.tryAgain : A.save}</button>
        </div>
        <p className="ask-note">{noFolder ? A.noteNoFolder : A.note}</p>
      </div>
      {more > 0 && <p className="ask-more">{T.memo.more(more)}</p>}
    </div>
  );
}
