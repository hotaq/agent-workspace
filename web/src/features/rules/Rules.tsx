// S36: the Rules section of Bot settings, wired to Rust. One write at a time, and the list is read again after each, so a
// rule added in a chat meanwhile shows and is never written over (every write is one rule, by its id).
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { BS } from "../../copy/botsettings.ts";
import { R } from "../../copy/rules.ts";
import { focusWithDeferredRing } from "../../ui/focus.ts";
import type { Api, ErrorPayload } from "../chat/chat.ts";
import type { Rule } from "./RuleCard.tsx";
import { type RulePanel, type RuleRow, RulesSection } from "./RulesLook.tsx";

/** A refused text: said under the field, Save off until it changes. (A text too long never gets this far.) */
const REFUSED: Record<string, string> = { rule_secret: R.settings.refused.secret, rule_hidden: R.settings.refused.hidden, rule_same: R.chat.done.already, rule_full: R.settings.full };
const FIELD = ".mem-panel .field";
const rowAt = (id: string) => `[data-row="${CSS.escape(id)}"]`;

/** The list as read, with the rows just deleted left where they were */
const merge = (shown: RuleRow[], live: Rule[]) => {
  const out: RuleRow[] = [...live];
  shown.forEach((r, i) => {
    if (r.gone) out.splice(i > 0 ? out.findIndex((o) => o.id === shown[i - 1]!.id) + 1 : 0, 0, r);
  });
  return out;
};

export function BotRules({ api, bot, name }: { api: Api; bot: string; name: string }) {
  const [rows, setRows] = useState<RuleRow[]>();
  /** why the list can't be read */
  const [broken, setBroken] = useState<string>();
  const [panel, setPanel] = useState<RulePanel>();
  const [noFinder, setNoFinder] = useState(false);
  const [working, setWorking] = useState(false);
  const busy = useRef(false);
  const root = useRef<HTMLDivElement>(null);
  /** where focus goes once that is on screen, and whether the last press was a key */
  const next = useRef<string>(undefined);
  const keys = useRef(false);
  useLayoutEffect(() => {
    const element = next.current ? root.current?.querySelector<HTMLElement>(next.current) : null;
    if (!element) return;
    next.current = undefined;
    focusWithDeferredRing(element, { showRing: keys.current, preventScroll: false });
    if (element instanceof HTMLTextAreaElement) element.setSelectionRange(element.value.length, element.value.length);
  });

  const kind = (e: unknown) => (e as ErrorPayload | undefined)?.kind ?? "other";
  /** false: it can't be read */
  const load = async (drop?: string) => {
    try {
      const live = await api.invoke<Rule[]>("rule_list", { bot });
      if (!Array.isArray(live)) return false;
      setRows((shown) => merge((shown ?? []).filter((r) => r.id !== drop), live));
      // the rule under the open field is gone: what is typed stays, as a new rule
      setPanel((p) => (p && p.id !== null && !live.some((r) => r.id === p.id) ? { ...p, id: null } : p));
      setBroken(undefined);
      return true;
    } catch (e) {
      setBroken(kind(e));
      return false;
    }
  };
  const run = async (job: () => Promise<unknown>) => {
    if (busy.current) return;
    busy.current = true;
    setWorking(true);
    try {
      await job();
    } finally {
      busy.current = false;
      setWorking(false);
    }
  };
  useEffect(() => void load(), []); // eslint-disable-line react-hooks/exhaustive-deps

  /** true: the file can't be read any more, and the section says so (what is typed stays for Try again) */
  const unreadable = (e: unknown) => {
    if (kind(e) !== "rule_unreadable") return false;
    next.current = "[data-retry]";
    setBroken("rule_unreadable");
    return true;
  };

  const save = () => panel && run(async () => {
    const { id, text } = panel;
    try {
      await (id === null ? api.invoke("rule_create", { bot, text }) : api.invoke("rule_update", { bot, id, text }));
      next.current = id === null ? "[data-add]" : rowAt(id);
      await load();
      setPanel(undefined);
    } catch (e) {
      if (unreadable(e)) return;
      const why = REFUSED[kind(e)];
      if (kind(e) !== "rule_not_saved") await load();
      next.current = FIELD;
      setPanel((p) => p && { id: p.id, text, ...(why ? { error: why } : { failed: BS.failed }) });
    }
  });

  const remove = () => panel?.id != null && run(async () => {
    const { id, text } = panel;
    try {
      await api.invoke("rule_delete", { bot, id });
      next.current = `[data-undo="${CSS.escape(id!)}"]`;
      setRows((shown) => shown?.map((r) => (r.id === id ? { ...r, gone: true, error: undefined } : r)));
      setPanel(undefined);
      await load();
    } catch (e) {
      if (unreadable(e)) return;
      if (kind(e) === "rule_changed") { // gone already
        await load();
        next.current = "[data-add]";
        setPanel(undefined);
      } else {
        next.current = FIELD;
        setPanel({ id, text, failed: BS.failed });
      }
    }
  });

  const undo = (id: string) => run(async () => {
    const at = rows!.findIndex((r) => r.id === id);
    try {
      const made = await api.invoke<Rule>("rule_create", { bot, text: rows![at]!.text, at: rows!.slice(0, at).filter((r) => !r.gone).length });
      next.current = rowAt(made.id);
      await load(id);
    } catch (e) {
      if (unreadable(e)) return;
      if (kind(e) === "rule_same") { // it is a rule again already
        next.current = "[data-add]";
        await load(id);
      } else {
        const error = kind(e) === "rule_full" ? R.settings.full : R.chat.problem.notUndoneYet();
        await load();
        setRows((shown) => shown?.map((r) => (r.id === id ? { ...r, error } : r)));
      }
    }
  });

  const retry = () => run(async () => {
    setNoFinder(false);
    if (!(await load())) return;
    next.current = panel ? FIELD : "[data-add]";
  });

  // no path goes out or comes back. A file that is gone by now fails too: reading again then shows the empty list
  const show = () => run(async () => {
    setNoFinder(false);
    try {
      await api.invoke("rule_reveal");
    } catch {
      if (await load()) next.current = "[data-add]";
      else setNoFinder(true);
    }
  });

  const open = (id: string | null) => {
    if (busy.current) return;
    next.current = FIELD;
    setPanel({ id, text: rows?.find((r) => r.id === id)?.text ?? "" });
  };
  const cancel = () => {
    if (busy.current || !panel) return;
    next.current = panel.id === null ? "[data-add]" : rowAt(panel.id);
    setPanel(undefined);
  };

  if (!rows && !broken) return null;
  return (
    <div ref={root} onKeyDownCapture={() => (keys.current = true)} onPointerDownCapture={() => (keys.current = false)}>
      <RulesSection bot={name} rows={broken ? null : rows!} panel={panel} onAdd={() => open(null)} onEdit={open} onUndo={(id) => void undo(id)}
        // a rule is one line: a pasted break becomes a space here, where the owner sees it
        onText={working ? undefined : (text) => setPanel((p) => p && { id: p.id, text: text.replace(/[\r\n\u2028\u2029]+/g, " ") })}
        onDelete={() => void remove()} onCancel={cancel} onSave={() => void save()} onRetry={() => void retry()}
        onShow={broken === "rule_unreadable" ? () => void show() : undefined} noFinder={noFinder} />
    </div>
  );
}
