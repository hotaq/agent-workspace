// S27 PR 2: the Settings page, MCP servers. The state, the mcp_* invokes, the keyboard and the focus; how it looks is
// McpLook.tsx (UX/UI). What reaches this file is a server's name, its status and which variable names have a saved
// value (Security rule 9): never a saved command, argument, variable value or header. What the owner types in the form
// goes to Rust once, in mcp_server_save, and the form is emptied. Rust shows the native confirmation (rule 7) and keeps
// removed servers for Undo; here Undo, on/off, edit info and remove only ever send a server's name.
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { Mark } from "../../ui/Brand.tsx";
import type { Api } from "../chat/chat.ts";
import { T } from "../../copy/strings.ts";
import { S } from "../../copy/settings.ts";
import { focusWithDeferredRing } from "../../ui/focus.ts";
import { DRAG } from "../../app/titlebar.ts";
import { type McpErrors, type McpServer, type McpStatus, type McpVar, McpHead, McpServers, ServerForm } from "./McpLook.tsx";

/** How long a removed server shows Undo here (Rust keeps its copy a little longer, then forgets it) */
export const UNDO_MS = 10_000;
/** The list is read again every few seconds, so Running and Failed follow the chats */
export const REFRESH_MS = 4_000;

type Row = { name: string; status: McpStatus; why?: string };
type Gone = { name: string; index: number };
type Open = { mode: "add" } | { mode: "edit"; name: string };
type Saved = { target: boolean; vars: string[] };

const CloseIcon = <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M5 5l8 8M13 5l-8 8" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" /></svg>;
const kindOf = (e: unknown) => (typeof e === "object" && e !== null && "kind" in e ? String((e as { kind: unknown }).kind) : "other");
/** The field an error belongs under; everything else goes above the buttons */
const place = (kind: string): McpErrors =>
  kind === "name_invalid" || kind === "name_reserved" || kind === "name_taken" ? { name: kind }
    : kind === "program_missing" || kind === "program_unsafe" || kind === "program_shell" || kind === "program_in_bot_folder" ? { target: kind }
      : { form: kind };

export function SettingsPage({ api, toolbar, behind, onClose }: {
  api: Api;
  toolbar?: ReactNode;
  behind: boolean;
  onClose: (showRing: boolean) => void;
}) {
  const [rows, setRows] = useState<Row[] | null>(null);
  const [loadFailed, setLoadFailed] = useState(false);
  const [gone, setGone] = useState<Gone[]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  const [open, setOpen] = useState<Open | null>(null);
  const [name, setName] = useState("");
  const [target, setTarget] = useState("");
  const [args, setArgs] = useState("");
  const [vars, setVars] = useState<McpVar[]>([]);
  const [saved, setSaved] = useState<Saved | undefined>(undefined);
  const [errors, setErrors] = useState<McpErrors>({});
  const root = useRef<HTMLElement>(null);
  const close = useRef<HTMLButtonElement>(null);
  const alive = useRef(true);
  const busy = useRef(false);
  const timers = useRef(new Map<string, ReturnType<typeof setTimeout>>());
  const goneRef = useRef<Gone[]>([]);
  /** where the focus goes when the form closes: the row's Edit button (a name) or Add a server (null) */
  const back = useRef<{ edit: string | null } | null>(null);
  const opened = useRef(false);
  /** a variable row just added: its Name field (Add a variable) or its Value field (Replace) takes the focus */
  const newRow = useRef<"name" | "value" | null>(null);

  useLayoutEffect(() => {
    if (close.current) return focusWithDeferredRing(close.current);
  }, []);

  const apply = useCallback((list: Row[]) => { if (alive.current) { setRows(list); setLoadFailed(false); } }, []);
  const refresh = useCallback(async () => {
    try {
      apply(await api.invoke<Row[]>("mcp_servers_list"));
    } catch {
      if (alive.current) setLoadFailed(true);
    }
  }, [api, apply]);
  useEffect(() => {
    alive.current = true;
    void refresh();
    const tick = setInterval(() => void refresh(), REFRESH_MS);
    const waiting = timers.current;
    return () => {
      alive.current = false;
      clearInterval(tick);
      // a server removed a moment ago can no longer be undone from a page that is closed: Rust drops its copy now
      for (const t of waiting.values()) clearTimeout(t);
      waiting.clear();
      for (const g of goneRef.current) void api.invoke("mcp_server_forget", { name: g.name }).catch(() => {});
    };
  }, [api, refresh]);

  // the form's first field, or the button the owner came from, once the form opens or closes
  useEffect(() => {
    if (!opened.current && open === null) return;
    opened.current = true;
    if (open) {
      root.current?.querySelector<HTMLElement>(".srv-form input")?.focus();
    } else if (back.current) {
      const { edit } = back.current;
      back.current = null;
      const btn = edit === null
        ? root.current?.querySelector<HTMLElement>("button.add")
        : [...(root.current?.querySelectorAll<HTMLElement>("button.icon") ?? [])].find((b) => b.getAttribute("aria-label") === S.mcp.edit(edit));
      (btn ?? close.current)?.focus();
    }
  }, [open]);

  useEffect(() => {
    if (!newRow.current) return;
    const rows = root.current?.querySelectorAll<HTMLInputElement>(".kv");
    rows?.[rows.length - 1]?.querySelectorAll("input")[newRow.current === "name" ? 0 : 1]?.focus();
    newRow.current = null;
  }, [vars.length]);

  const forget = (n: string) => {
    const t = timers.current.get(n);
    if (t) clearTimeout(t);
    timers.current.delete(n);
    goneRef.current = goneRef.current.filter((g) => g.name !== n);
    setGone(goneRef.current);
  };
  const emptyForm = () => {
    setName(""); setTarget(""); setArgs(""); setVars([]); setSaved(undefined); setErrors({});
  };
  const shut = () => {
    back.current = { edit: open && open.mode === "edit" ? open.name : null };
    emptyForm();
    setOpen(null);
  };

  // the form is empty whenever it is closed (`shut` empties it, a value never waits in state), so Add starts from nothing
  const beginAdd = () => {
    setProblem(null);
    setOpen({ mode: "add" });
  };
  const beginEdit = async (n: string) => {
    setProblem(null);
    let info: { name: string; set: boolean }[];
    try {
      info = await api.invoke<{ name: string; set: boolean }[]>("mcp_server_edit_info", { name: n });
    } catch (e) {
      if (alive.current) setProblem(kindOf(e));
      return;
    }
    if (!alive.current) return;
    emptyForm();
    setName(n);
    setSaved({ target: true, vars: info.filter((v) => v.set).map((v) => v.name) });
    setVars(info.filter((v) => !v.set).map((v) => ({ name: v.name, value: "" })));
    setOpen({ mode: "edit", name: n });
  };
  const replace = (what: string) => {
    if (!saved) return;
    if (what === "target") setSaved({ ...saved, target: false });
    else {
      setSaved({ ...saved, vars: saved.vars.filter((v) => v !== what) });
      newRow.current = "value";
      setVars((list) => [...list, { name: what, value: "" }]);
    }
  };

  const dirty = open?.mode === "add" || (open?.mode === "edit" && (name !== open.name || saved?.target === false || vars.some((v) => v.name.trim() !== "")));
  const canSubmit = !!open && name.trim() !== "" && (saved?.target === true || target.trim() !== "") && !!dirty
    && vars.every((v) => v.name.trim() === "" || v.value !== "");

  const submit = async () => {
    if (!open || !canSubmit || busy.current) return;
    busy.current = true;
    setErrors({});
    const fresh = vars.filter((v) => v.name.trim() !== "").map((v) => ({ name: v.name.trim(), value: v.value }));
    const keep = (saved?.vars ?? []).map((n) => ({ name: n, value: null }));
    const input = {
      name: name.trim(),
      edit: open.mode === "edit" ? open.name : null,
      program: saved?.target ? null : target.trim(),
      args: saved?.target ? null : args.split("\n").filter((l) => l !== ""),
      env: [...keep, ...fresh],
    };
    try {
      const list = await api.invoke<Row[]>("mcp_server_save", { input });
      if (!alive.current) return;
      apply(list);
      shut();
    } catch (e) {
      if (!alive.current) return;
      // an edit that keeps its program shows no Program field: what belongs under it goes above the buttons, not nowhere
      const at = place(kindOf(e));
      setErrors(saved?.target && at.target ? { form: at.target } : at);
    } finally {
      busy.current = false;
    }
  };

  const toggle = async (n: string) => {
    const row = rows?.find((r) => r.name === n);
    if (!row) return;
    setProblem(null);
    try {
      apply(await api.invoke<Row[]>("mcp_server_toggle", { name: n, on: row.status === "off" }));
    } catch (e) {
      if (alive.current) setProblem(kindOf(e));
    }
  };
  const remove = async (n: string) => {
    setProblem(null);
    const index = rows?.findIndex((r) => r.name === n) ?? -1;
    try {
      const list = await api.invoke<Row[]>("mcp_server_remove", { name: n });
      if (!alive.current) return;
      apply(list);
      if (open?.mode === "edit" && open.name === n) shut();
      goneRef.current = [...goneRef.current.filter((g) => g.name !== n), { name: n, index: Math.max(0, index) }];
      setGone(goneRef.current);
      timers.current.set(n, setTimeout(() => {
        forget(n);
        void api.invoke("mcp_server_forget", { name: n }).catch(() => {});
      }, UNDO_MS));
    } catch (e) {
      if (alive.current) setProblem(kindOf(e));
    }
  };
  const undo = async (n: string) => {
    setProblem(null);
    try {
      const list = await api.invoke<Row[]>("mcp_server_undo", { name: n });
      if (!alive.current) return;
      forget(n);
      apply(list);
    } catch (e) {
      if (alive.current) setProblem(kindOf(e));
    }
  };

  const shown = useMemo<McpServer[]>(() => {
    const list: McpServer[] = (rows ?? []).map((r) => ({ name: r.name, status: r.status, why: r.why }));
    for (const g of [...gone].sort((a, b) => a.index - b.index)) {
      if (!list.some((s) => s.name === g.name)) list.splice(Math.min(g.index, list.length), 0, { name: g.name, status: "off", gone: true });
    }
    return list;
  }, [rows, gone]);

  const form = open && (
    <ServerForm
      mode={open.mode} name={name} target={target} args={args} vars={vars} saved={saved} errors={errors} canSubmit={canSubmit}
      onName={setName} onTarget={setTarget} onArgs={setArgs}
      onVar={(i, v) => setVars((list) => list.map((x, j) => (j === i ? v : x)))}
      onAddVar={() => { newRow.current = "name"; setVars((list) => [...list, { name: "", value: "" }]); }}
      onRemoveVar={(i) => setVars((list) => list.filter((_, j) => j !== i))}
      onReplace={replace} onCancel={shut} onSubmit={() => void submit()}
      onRemove={open.mode === "edit" ? () => void remove(open.name) : undefined}
    />
  );

  return (
    <section ref={root} className="pane mem settings" inert={behind || undefined} aria-label={S.page} onKeyDown={(e) => {
      if (e.key !== "Escape" || e.nativeEvent.isComposing) return;
      e.stopPropagation();
      if (open) shut();
      else onClose(true);
    }}>
      <header {...DRAG}>
        {toolbar}
        <h1><Mark />{T.app}</h1><span className="chat-name">{S.page}</span>
        <button type="button" ref={close} className="icon memory-close" aria-label={S.close} onClick={(e) => onClose(e.detail === 0)}>{CloseIcon}</button>
      </header>
      <main>
        <div className="col">
          {loadFailed && rows === null
            ? <>
                <McpHead />
                <div className="mem-err" role="alert">
                  <p>{S.mcp.loadFailed}</p>
                  <button type="button" className="act quiet" onClick={() => void refresh()}>{S.mcp.retry}</button>
                </div>
              </>
            : rows !== null && (
              <>
                <McpServers servers={shown}
                  notice={problem ? <p className="field-err" role="alert">{S.mcp.error[problem] ?? S.mcp.error.other}</p> : undefined} editing={open?.mode === "edit" ? open.name : undefined} form={form || undefined}
                  onToggle={(n) => void toggle(n)} onEdit={(n) => void beginEdit(n)} onRemove={(n) => void remove(n)} onUndo={(n) => void undo(n)} onAdd={beginAdd} />
              </>
            )}
        </div>
      </main>
    </section>
  );
}
