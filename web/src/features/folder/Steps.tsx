// S10 mock A: one quiet line per step of a folder chat's turn (native <details>), and the line each card leaves.
// Split with UX/UI (#PR 3): this file's props, ARIA, labels, details/summary, order and data-* are the logic's; the
// look (app.css) and the icons (each `.ico` span) are UX/UI's. Every text is React text, never HTML.
import { memo, useState } from "react";
import { T } from "../../copy/strings.ts";
import { Chevron, Glyph, type GlyphName } from "../../ui/icons.tsx";
import { MemoryLine, type UndoResult } from "../memory/MemoryLine.tsx";
import { refusedView } from "../rules/RuleCard.tsx";
import { RuleLine } from "../rules/RulesLook.tsx";
import { type LogLine, type MemRow, type Row, type Step, type StepKind, baseName, diffLines, hasBody, logState, logText, outputLines, shownPath, stepView } from "./folder.ts";

const KIND_GLYPH: Record<StepKind, GlyphName> = { cmd: "term", file: "file", edit: "file", web: "web", mcp: "plug", blocked: "no" };

/** `folder`: the chat's folder (real path): a file inside it is named from there (mock A). S28: `onUndo` and `onOpenMemory` are the memory
 *  lines' (Undo, "Open Memory"); with none, a memory line has no button */
export const Steps = memo(function Steps({ rows, folder = null, onUndo, onOpenMemory, bot = "Default", onOpenRules }: { rows: Row[]; folder?: string | null; onUndo?: (row: MemRow, confirmed: boolean) => Promise<UndoResult>; onOpenMemory?: () => void; /** S36: the chat's bot, for a refused rule's line */ bot?: string; onOpenRules?: () => void }) {
  if (rows.length === 0) return null;
  const scopeName = folder ? baseName(folder) : T.memo.allChats;
  const ruleLine = (r: MemRow) => {
    const view = refusedView(r.error ?? "", r.text);
    return view && <RuleLine key={r.id} line={view} bot={bot} onAct={() => onOpenRules?.()} />;
  };
  return (
    <div className="steps" data-testid="steps">
      {rows.map((r) =>
        r.row === "log" ? <Log key={r.id} line={r} /> : r.row !== "mem" ? <StepLine key={r.id} step={r} folder={folder} /> : r.rule ? ruleLine(r) : <MemoryLine key={r.id} row={r} scopeName={scopeName} onUndo={onUndo} onOpenMemory={onOpenMemory} />,
      )}
    </div>
  );
});

function Log({ line }: { line: LogLine }) {
  return (
    <div className="step flat answered" data-kind={line.kind} data-state={logState(line)} data-testid="step-log">
      <div className="sum">
        <Glyph name={logState(line) === "done" ? "ok" : "no"} />
        <span className="verb">{logText(line)}</span>
        <span className="tgt" title={line.target || undefined}>{line.target}</span>
        <span className="meta" />
      </div>
    </div>
  );
}

/** A running step is open; a finished one starts closed and opens on click; one that finishes keeps how it was */
function StepLine({ step, folder }: { step: Step; folder: string | null }) {
  const [open, setOpen] = useState(step.state === "running");
  const v = stepView(step, folder);
  const running = step.state === "running";
  const meta =
    v.add !== undefined ? (
      <span className="meta"><span className="add">+{v.add}</span> <span className="del">−{v.del}</span></span>
    ) : (
      <span className="meta">{v.bad && v.meta ? <span className="bad">{v.meta}</span> : v.meta}</span>
    );
  const sum = (
    <>
      {running && step.kind === "cmd" ? <span className="spin-s" aria-hidden="true" /> : <Glyph name={KIND_GLYPH[step.kind]} />}
      <span className="verb">{v.verb}</span>
      <span className="tgt" title={fullTarget(step, v.target)}>{v.target}</span>
      {meta}
    </>
  );
  const data = { "data-kind": step.kind, "data-state": step.state, "data-testid": "step" };
  if (!hasBody(step)) {
    return (
      <div className="step flat" {...data}>
        <div className="sum">{sum}</div>
      </div>
    );
  }
  return (
    <details className="step" open={open} onToggle={(e) => setOpen(e.currentTarget.open)} {...data}>
      <summary>
        {sum}
        <Chevron to="right" />
      </summary>
      <div className="step-body">{open && <Body step={step} folder={folder} />}</div>
    </details>
  );
}

/** The tooltip: the whole target, as a cut-off line can't show it (a command, a full path, a URL or the text looked for) */
function fullTarget(step: Step, shown: string): string | undefined {
  if (step.kind === "cmd" || step.kind === "blocked") return step.path ?? step.command;
  if ((step.kind === "edit" || step.kind === "file") && step.files?.length === 1) return step.files[0].path;
  return shown || undefined;
}

function Body({ step, folder }: { step: Step; folder: string | null }) {
  const [all, setAll] = useState(false);
  switch (step.kind) {
    case "cmd":
    case "blocked": {
      if (step.why !== undefined) return <p className="res">{Object.hasOwn(T.step.blockedWhy, step.why) ? T.step.blockedWhy[step.why] : T.step.blockedWhy.other}</p>;
      const out = outputLines(step.out);
      const running = step.state === "running";
      if (out.total === 0) return <p className="res">{step.cut ? T.step.notKept : T.step.noOutput}</p>;
      const more = !running && out.total > out.tail.length;
      return (
        <>
          <pre className={running ? "live" : undefined}>{(all ? out.all : out.tail).join("\n")}</pre>
          {more && (
            <button className="lines" type="button" aria-expanded={all} onClick={() => setAll((a) => !a)}>
              {all ? T.step.showLess : T.step.showAll(out.total)}
            </button>
          )}
        </>
      );
    }
    case "edit":
    case "file": {
      const files = (step.files ?? []).filter((f) => f.diff !== "");
      const all = step.files ?? [];
      return (
        <>
          {step.cut && <p className="res">{T.step.notKept}</p>}
          {/* diffs not kept: the files are still named (Tester #80) */}
          {step.cut && all.length > 1 && all.map((f, i) => <p className="f-path" key={`cut-${i}`} title={f.path}>{shownPath(f.path, folder)}</p>)}
          {files.map((f, i) => (
            <div className="file" key={i}>
              {files.length > 1 && <p className="f-path" title={f.path}>{shownPath(f.path, folder)}</p>}
              <pre className="diff">
                {diffLines(f.diff).map((l, j) => (
                  <span key={j} className={l.cls || undefined}>{l.text}{"\n"}</span>
                ))}
              </pre>
            </div>
          ))}
        </>
      );
    }
    case "web":
      return (
        <ul className="urls">
          {(step.urls ?? []).map((u, i) => (
            <li key={i} title={u.title ?? undefined}>{u.url}</li>
          ))}
          {(step.urls ?? []).length === 0 && step.action?.url && <li>{step.action.url}</li>}
        </ul>
      );
    case "mcp":
      return (
        <>
          {step.args && <pre>{step.args}</pre>}
          {(step.result ?? []).length > 0 && <p className="res">{step.result!.join("\n")}</p>}
          {step.error && <p className="res bad">{step.error}</p>}
        </>
      );
  }
}
