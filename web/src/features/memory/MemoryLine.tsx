// S28 PR 4: the line a memory tool leaves in a turn's steps (docs/design/S28-memory, direction A, round 2): "Saved to memory “…” · Undo", the
// tag when the turn read a file or a web page, "Removed", the refusals and one folded "Read N memories". Every word is Thoth's, built from
// what Rust kept (Security I61/I62): never the model's words. Undo sends nothing to the model.
import { useEffect, useRef, useState } from "react";
import { T } from "../../copy/strings.ts";
import { Glyph } from "../../ui/icons.tsx";
import { type MemRow, memLineText } from "../folder/folder.ts";

/** What Undo came to: `gone` (removed, or already gone), `edited` (you changed it since: it asks first), `failed` */
export type UndoResult = "gone" | "edited" | "failed";

export function MemoryLine({ row, scopeName, onUndo, onOpenMemory }: {
  row: MemRow;
  /** The folder's name, or `all chats`: what a "memory is full" line names */
  scopeName: string;
  onUndo?: (row: MemRow, confirmed: boolean) => Promise<UndoResult>;
  onOpenMemory?: () => void;
}) {
  const L = T.memo.line;
  const [busy, setBusy] = useState(false);
  const [ask, setAsk] = useState(false);
  const [failed, setFailed] = useState(false);
  const line = useRef<HTMLDivElement>(null);
  const was = useRef(!!row.gone);
  useEffect(() => {
    // the button that had focus left with the Undo: the line keeps it (a screen reader hears "Removed")
    const at = document.activeElement;
    if (row.gone && !was.current && (at === document.body || line.current?.contains(at))) line.current?.focus();
    was.current = !!row.gone;
  }, [row.gone]);

  const undo = (confirmed: boolean) => {
    if (busy || !onUndo) return;
    setBusy(true);
    setFailed(false);
    onUndo(row, confirmed).then(
      (r) => {
        setBusy(false);
        if (r === "edited") setAsk(true);
        else if (r === "failed") setFailed(true);
        else setAsk(false);
      },
      () => {
        setBusy(false);
        setFailed(true);
      },
    );
  };

  if (row.how === "read") {
    return (
      <div className="step flat mem-step" data-kind="mem" data-state="done" data-testid="mem-line">
        <div className="sum"><Glyph name="note" /><span className="verb">{L.readVerb}</span><span className="tgt say">{L.read(row.count ?? 0)}</span><span className="meta" /></div>
      </div>
    );
  }
  if (row.how === "refused") {
    const e = L.refused[row.error ?? "other"] ?? L.refused.other;
    const full = row.error === "memory_full";
    return (
      <div className="step flat mem-step err" data-kind="mem" data-state="declined" data-testid="mem-line">
        <div className="sum">
          <Glyph name="no" />
          <span className="verb wrap">{typeof e === "function" ? e(scopeName) : e}</span>
          <span className="meta">{full && onOpenMemory && <button className="mini" type="button" onClick={onOpenMemory}>{L.openMemory}</button>}</span>
        </div>
      </div>
    );
  }
  const text = row.text ?? "";
  const off = row.gone || row.how === "cancelled";
  const tagged = row.outside === true;
  const verb = row.how === "cancelled" ? L.notSaved : row.scope === "all" ? L.savedAll : L.saved;
  const cls = `step flat mem-step${off ? " off" : ""}${tagged ? " wrap" : ""}`;
  let meta: React.ReactNode = null;
  if (row.how === "cancelled") meta = <span>{L.cancelled}</span>;
  else if (row.gone) meta = <span role="status">{L.removed}</span>;
  else if (onUndo) {
    meta = (
      <>
        {failed && <span className="bad" role="alert">{L.undoFailed}</span>}
        <button className="mini" type="button" aria-disabled={busy || undefined} onClick={() => undo(false)}>{busy ? L.undoing : L.undo}</button>
      </>
    );
  }
  return (
    <>
      <div ref={line} tabIndex={-1} className={cls} data-kind="mem" data-state={off ? "declined" : "done"} data-testid="mem-line">
        <div className="sum">
          <Glyph name="note" />
          <span className="verb">{verb}</span>
          <span className="tgt say" title={text}>
            “{memLineText(text)}”
            {tagged && <span className="mtag" title={L.tagWhy}>{L.tag}</span>}
          </span>
          <span className="meta">{ask ? null : meta}</span>
        </div>
      </div>
      {ask && !row.gone && (
        <div className="step flat mem-step wrap" data-kind="mem" data-testid="mem-ask" role="alert">
          <div className="sum">
            <span className="verb wrap">{L.editedAsk}</span>
            <span className="meta">
              <button className="mini" type="button" aria-disabled={busy || undefined} onClick={() => undo(true)}>{L.editedYes}</button>
              <button className="mini flat" type="button" onClick={() => setAsk(false)}>{L.editedNo}</button>
            </span>
          </div>
        </div>
      )}
    </>
  );
}
