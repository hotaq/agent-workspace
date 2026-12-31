// S36 PR 4: what the rule card and its line do. RulesLook.tsx draws them; this file talks to Rust through the callbacks
// it is given and never shows a refused text of its own: every reason is fixed wording from copy/rules.ts.
import { useEffect, useRef, useState } from "react";
import { R } from "../../copy/rules.ts";
import { focusWithDeferredRing } from "../../ui/focus.ts";
import { type ErrorPayload } from "../chat/chat.ts";
import { type Suggestion, type SuggestionEnd } from "../memory/SuggestCard.tsx";
import { type RuleAct, RuleLine, type RuleLineView, tooMany } from "./RulesLook.tsx";

export type Rule = { id: string; text: string };
/** The line a rule card leaves. `id`: the saved rule (Undo needs it); `old`: the text a replace took the place of */
export type RuleDone = { view: RuleLineView; id?: string; old?: string };

type Why = keyof typeof R.chat.problem;
/** Rust's refusal codes that have their own words */
const WHY: Record<string, Why> = { rule_long: "tooLong", rule_full: "full", rule_unreadable: "unreadable", rule_secret: "secret", rule_hidden: "hidden" };
const kindOf = (e: unknown) => (e as ErrorPayload | undefined)?.kind ?? "";

/** The line of a `rule_add` call Rust refused before any card (the activity row). `null`: nothing to tell the owner */
export function refusedView(error: string, text = ""): RuleLineView | null {
  if (error === "rule_same") return { kind: "already", text }; // a row that names no rule shows the words alone
  const why: Why | undefined = error === "rule_changed" ? "stale" : WHY[error];
  return why ? { kind: "problem", why } : null;
}

export function RuleCard({ s, bot, focus, onSave, onEnd }: {
  s: Suggestion;
  bot: string;
  /** The chat is at its end and the message box is empty: the card may take focus as it comes */
  focus: boolean;
  onSave: (cmd: "rule_card_accept" | "rule_card_replace", text?: string) => Promise<Rule>;
  onEnd: (how: SuggestionEnd, done?: RuleDone) => void;
}) {
  const host = useRef<HTMLDivElement>(null);
  const [draft, setDraft] = useState<string | null>(null); // not null: Edit
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const busyNow = useRef(false); // two presses in one frame still send once
  const editing = draft !== null;
  const wasEditing = useRef(false);
  useEffect(() => {
    const btn = host.current?.querySelector("button");
    if (!focus || !btn) return;
    host.current!.scrollIntoView?.({ block: "nearest" });
    return focusWithDeferredRing(btn);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps -- once, when the card comes
  useEffect(() => {
    if (editing === wasEditing.current) return;
    wasEditing.current = editing;
    const field = host.current?.querySelector("textarea");
    if (field) {
      field.focus();
      field.setSelectionRange(field.value.length, field.value.length);
    } else host.current?.querySelectorAll("button")[1]?.focus(); // back to the question, on Edit
  }, [editing]);

  const save = (cmd: "rule_card_accept" | "rule_card_replace") => {
    if (draft !== null && (tooMany(draft) > 0 || !draft.trim())) return;
    busyNow.current = true;
    setBusy(true);
    setError(undefined);
    onSave(cmd, draft ?? undefined).then(
      (rule) => onEnd("saved", cmd === "rule_card_replace"
        ? { view: { kind: "replaced", text: rule.text }, id: rule.id, old: s.replaces!.text }
        : { view: { kind: "added", text: rule.text }, id: rule.id }),
      (e: unknown) => {
        busyNow.current = false;
        setBusy(false);
        const kind = kindOf(e);
        if (kind === "suggestion_gone") return onEnd("gone");
        // nothing left to ask: the card goes and its line says why
        if (kind === "rule_same") return onEnd("dismissed", { view: { kind: "already", text: draft ?? s.text } });
        if (kind === "rule_changed" && s.replaces) return onEnd("dismissed", { view: { kind: "problem", why: "stale" } });
        const why = WHY[kind];
        setError(why ? R.chat.problem[why](bot) : R.chat.problem.failed()); // the card stays, with its text
        host.current?.querySelector("textarea")?.focus();
      },
    );
  };
  const act = (a: RuleAct) => {
    if (busyNow.current) return;
    if (a === "edit") { setError(undefined); setDraft(s.text); }
    else if (a === "both") save("rule_card_accept");
    else if (a === "yes") save(s.replaces ? "rule_card_replace" : "rule_card_accept");
    else if (editing) { setDraft(null); setError(undefined); }
    else onEnd("dismissed", { view: s.replaces ? { kind: "kept", text: s.replaces.text } : { kind: "notAdded", text: s.text } });
  };
  const line: RuleLineView = draft !== null ? { kind: "edit", text: draft } : s.replaces ? { kind: "swap", old: s.replaces.text, text: s.text } : { kind: "ask", text: s.text };
  // no warning only when Rust says the chat holds its owner's text alone
  return <RuleLine host={host} line={line} outside={s.outside !== false} bot={bot} busy={busy} error={error} onAct={act}
    onText={busy ? undefined : (text) => { setDraft(text.replace(/[\r\n\u2028\u2029]+/g, " ")); setError(undefined); }} />;
}

/** The line a card left. Undo keeps its own result here; the line keeps focus when its button goes */
export function RuleResult({ done, bot, onUndo, onOpenRules }: { done: RuleDone; bot: string; onUndo: (args: { id: string; text: string; old?: string }) => Promise<unknown>; onOpenRules: () => void }) {
  const host = useRef<HTMLDivElement>(null);
  const [view, setView] = useState(done.view);
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const busyNow = useRef(false);
  const act = (a: RuleAct) => {
    if (a === "open") return onOpenRules();
    if (a !== "undo" || busyNow.current || done.id === undefined || !("text" in view)) return;
    busyNow.current = true;
    setBusy(true);
    setError(undefined);
    const end = (next?: RuleLineView) => {
      busyNow.current = false;
      setBusy(false);
      if (!next) return setError(R.chat.problem.notUndoneYet());
      const at = document.activeElement;
      if (at === document.body || host.current?.contains(at)) host.current?.focus();
      setView(next);
    };
    onUndo({ id: done.id, text: view.text, ...(done.old === undefined ? {} : { old: done.old }) }).then(
      () => end(done.old === undefined ? { kind: "removed", text: view.text } : { kind: "back", text: done.old }),
      (e: unknown) => end(kindOf(e) === "rule_changed" ? { kind: "problem", why: "notUndone" } : undefined),
    );
  };
  return <RuleLine host={host} line={view} bot={bot} busy={busy} error={error} onAct={act} />;
}
