// S36: the Rules section of Bot settings, wired to Rust. One write at a time, and the list is read again after each, so a
// rule added in a chat meanwhile shows and is never written over (every write is one rule, by its id). Typed words are
// never dropped without a press: like the Memory page, another row or leaving the page is refused until Save or Cancel.
import { type RefObject, useEffect, useLayoutEffect, useRef, useState } from "react";
import { BS } from "../../copy/botsettings.ts";
import { R } from "../../copy/rules.ts";
import { T } from "../../copy/strings.ts";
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
    if (!r.gone) return;
    // after the nearest row above it that is still there, else first
    const above = shown.slice(0, i).reverse().find((a) => out.some((o) => o.id === a.id));
    out.splice(out.findIndex((o) => o.id === above?.id) + 1, 0, r);
  });
  return out;
};

/** Asked before the window leaves the page. null: nothing typed would be lost; else the field to go back to */
export type RulesGuard = RefObject<(() => Promise<HTMLElement | null>) | null>;

export function BotRules({ api, bot, name, guard, land = false }: { api: Api; bot: string; name: string; guard?: RulesGuard; /** S36: "Open rules" brought you here */ land?: boolean }) {
  const [rows, setRows] = useState<RuleRow[]>();
  /** why the list can't be read; the ref is for the guard, which can't wait for a render (so is `typed`) */
  const [broken, setBrokenShown] = useState<string>();
  const unread = useRef(false);
  const setBroken = (why?: string) => {
    unread.current = !!why;
    setBrokenShown(why);
  };
  const [panel, setPanelShown] = useState<RulePanel>();
  const typed = useRef<RulePanel>(undefined);
  const setPanel = (to: RulePanel | undefined | ((p: RulePanel | undefined) => RulePanel | undefined)) => {
    typed.current = typeof to === "function" ? to(typed.current) : to;
    setPanelShown(typed.current);
  };
  /** the rule's text when its field opened */
  const was = useRef("");
  const [noFinder, setNoFinder] = useState(false);
  const [working, setWorking] = useState(false);
  const busy = useRef<Promise<unknown>>(undefined);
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

  // once the list is read (or can't be): the section at the top, focus on Add rule. With 20 rules Add rule is off, and
  // with no list it is missing: then the first control that works
  const landing = useRef(land);
  useLayoutEffect(() => {
    const at = root.current;
    if (!landing.current || !at) return;
    landing.current = false;
    const to = at.querySelector<HTMLElement>("[data-add]:not([aria-disabled])") ?? at.querySelector<HTMLElement>("[data-retry], [data-row]");
    at.scrollIntoView?.({ block: "start" });
    if (!to) return;
    focusWithDeferredRing(to);
    to.scrollIntoView?.({ block: "nearest" });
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
      // the list goes, and what had focus with it: Try again takes it
      if (!unread.current && (next.current || root.current?.contains(document.activeElement))) next.current = "[data-retry]";
      setBroken(kind(e));
      return false;
    }
  };
  const run = async (job: () => Promise<unknown>) => {
    if (busy.current) return;
    setWorking(true);
    busy.current = job().finally(() => {
      busy.current = undefined;
      setWorking(false);
    });
    await busy.current;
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
      // its place is after the nearest rule above it that is still there, by the file as it is now (none: first)
      const live = await api.invoke<Rule[]>("rule_list", { bot });
      const above = rows!.slice(0, at).reverse().find((r) => live.some((l) => l.id === r.id));
      const made = await api.invoke<Rule>("rule_create", { bot, text: rows![at]!.text, at: live.findIndex((l) => l.id === above?.id) + 1 });
      next.current = rowAt(made.id);
      // the rule takes its old row before the read, so the deleted rows below it stay below it
      setRows((shown) => shown?.map((r) => (r.id === id ? made : r)));
      await load();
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

  /** true: words are typed and not saved, so the field stays and says why. A field that is not on screen (the file can't
   *  be read) holds nobody: there is no Save or Cancel to press there */
  const keep = () => {
    const p = typed.current;
    if (!p || unread.current || (p.id === null ? !p.text.trim() : p.text === was.current)) return false;
    setPanel({ ...p, held: T.memoryPage.finishFirst });
    return true;
  };
  useLayoutEffect(() => {
    if (!guard) return;
    guard.current = async () => {
      await busy.current?.catch(() => {}); // a write on its way decides first
      return keep() ? root.current!.querySelector<HTMLElement>(FIELD) : null;
    };
    return () => void (guard.current = null);
  });

  const open = (id: string | null) => {
    if (busy.current) return;
    next.current = FIELD;
    if (keep()) return;
    was.current = rows?.find((r) => r.id === id)?.text ?? "";
    setPanel({ id, text: was.current });
  };
  const cancel = () => {
    if (busy.current || !panel) return;
    next.current = panel.id === null ? "[data-add]" : rowAt(panel.id);
    setPanel(undefined);
  };

  if (!rows && !broken) return null;
  return (
    // as on the Memory page: a key still held, or a second click, presses nothing that the first press put under it
    <div ref={root} className="bot-rules" onPointerDownCapture={() => (keys.current = false)} onKeyDownCapture={(e) => {
      keys.current = true;
      if (e.key === "Enter" && e.repeat) { e.preventDefault(); e.stopPropagation(); }
    }} onClickCapture={(e) => {
      if (e.detail > 1 && (e.target as Element).closest("li,.mem-panel,[data-add]")) { e.preventDefault(); e.stopPropagation(); }
    }}>
      <RulesSection bot={name} rows={broken ? null : rows!} busy={working} panel={panel} onAdd={() => open(null)} onEdit={open} onUndo={(id) => void undo(id)}
        // a rule is one line: a pasted break becomes a space here, where the owner sees it
        onText={working ? undefined : (text) => setPanel((p) => p && { id: p.id, text: text.replace(/[\r\n\u2028\u2029]+/g, " ") })}
        onDelete={() => void remove()} onCancel={cancel} onSave={() => void save()} onRetry={() => void retry()}
        onShow={broken === "rule_unreadable" ? () => void show() : undefined} noFinder={noFinder} />
    </div>
  );
}
