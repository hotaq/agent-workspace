// S10 PR 4: the chat's MCP servers, a second chip after the folder chip, and the list it opens (UX/UI's design,
// Shared/Transfers/s10-mcp-servers). Names and status only (Security rule 5): Rust sends nothing else.
// Split with UX/UI: props, ARIA, labels, order, keys and data-* are the logic's; the look (app.css) is UX/UI's.
import { useEffect, useRef, useState } from "react";
import { type Api } from "../chat/chat.ts";
import { T } from "../../copy/strings.ts";
import { Chevron, Glyph } from "../../ui/icons.tsx";

/** Rust `McpServer` (`chat_mcp_servers`) */
export type McpStatus = "connected" | "signIn" | "starting" | "failed";
export type McpServer = { name: string; status: McpStatus };
/** null: not asked yet, or not a folder chat; "failed": Codex didn't list them */
export type McpList = McpServer[] | "failed" | null;

/** While a server starts, the list is asked again this often, this many times at most */
export const MCP_RECHECK_MS = 2000;
export const MCP_RECHECKS = 5;

const DATA_STATUS: Record<McpStatus, string> = { connected: "connected", signIn: "needs sign-in", starting: "starting", failed: "failed" };
const known = (s: unknown): s is McpStatus => typeof s === "string" && Object.hasOwn(DATA_STATUS, s); // not "constructor" (Security #80)

/** The chat's servers, asked when `folder` is set (a folder chat that started: its folder) or changes, and each time
 *  `tick` changes (an MCP card closed); again while one is starting. A reply after the chat changed or went away is
 *  dropped. With `hold`, no folder keeps the last list instead of clearing it: Codex is starting again for the same
 *  chat ("Send again" after a timeout), and the chip stays until the new status comes (S12 follow-up). */
export function useMcpServers(api: Api, folder: string | null, tick: number, hold = false): McpList {
  const [list, setList] = useState<McpList>(null);
  useEffect(() => {
    if (folder === null) {
      if (!hold) setList(null);
      return;
    }
    let live = true;
    let tries = 0;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const ask = () =>
      api.invoke<McpServer[]>("chat_mcp_servers").then(
        (got) => {
          if (!live) return;
          // an unknown status counts as failed, as Rust does
          const servers = (Array.isArray(got) ? got : []).map((s) => ({ name: String(s?.name ?? ""), status: known(s?.status) ? s.status : "failed" }) as McpServer);
          setList(servers);
          if (servers.some((s) => s.status === "starting") && tries++ < MCP_RECHECKS) timer = setTimeout(ask, MCP_RECHECK_MS);
        },
        (e: { kind?: string } | null) => {
          if (!live) return;
          // the chat let go of its Codex meanwhile (it was left, or Codex stopped): nothing to say until it runs again,
          // and the next turn asks again (Tester #80: it stuck at "couldn't check")
          if (e?.kind === "not_running" || e?.kind === "not_open") setList((l) => (l === "failed" ? null : l));
          else setList("failed");
        },
      );
    ask();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [api, folder, tick, hold]);
  return list;
}

/** No chip while not asked yet or with no servers. Focus stays on the button; Esc, Tab away or a click outside
 *  closes the list. */
export function McpChip({ list }: { list: McpList }) {
  const [open, setOpen] = useState(false);
  const btn = useRef<HTMLButtonElement>(null);
  const pop = useRef<HTMLDivElement>(null);
  const M = T.mcp;

  useEffect(() => {
    if (!open) return;
    const away = (e: PointerEvent) => {
      if (!pop.current?.contains(e.target as Node) && !btn.current?.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("pointerdown", away);
    return () => document.removeEventListener("pointerdown", away);
  }, [open]);
  const empty = list === null || (Array.isArray(list) && list.length === 0);
  useEffect(() => {
    if (empty || list === "failed") setOpen(false);
  }, [empty, list]);

  if (list === null || list.length === 0) return null;
  if (list === "failed") {
    return (
      <span className="mcp">
        <span className="folder mcp-btn" title={M.failedTitle} data-testid="mcp-chip">
          <Glyph name="plug" />
          <span className="name">{M.failedName}</span>
          <span className="mcp-sum">{M.failedSum}</span>
        </span>
      </span>
    );
  }
  const problems = list.filter((s) => s.status === "signIn" || s.status === "failed").length;
  const starting = list.filter((s) => s.status === "starting").length;
  // a problem is told alone: starting is for a moment (UX/UI)
  const sum = problems > 0 ? (
    <span className={list.some((s) => s.status === "failed") ? "mcp-sum bad" : "mcp-sum"}>{M.notConnected(problems)}</span>
  ) : starting > 0 ? (
    <span className="mcp-sum wait">{M.starting(starting)}</span>
  ) : null;
  const onKey = (e: React.KeyboardEvent) => {
    if (e.key === "Escape" && open) {
      e.preventDefault();
      e.stopPropagation(); // closes the list only (not Stop, not Decline)
      setOpen(false);
    }
  };
  return (
    <span className="mcp">
      <button
        ref={btn}
        className="folder mcp-btn"
        type="button"
        aria-haspopup="dialog"
        aria-expanded={open}
        data-testid="mcp-chip"
        onClick={() => {
          btn.current?.focus(); // WebKit doesn't focus a clicked button: Esc and Tab away need it focused (UX/UI, PR 4)
          setOpen((o) => !o);
        }}
        onKeyDown={onKey}
        onBlur={() => setOpen(false)}
      >
        <Glyph name="plug" />
        <span className="name">{M.chip(list.length)}</span>
        {sum}
        <Chevron to="down" />
      </button>
      {open && (
        // a click inside keeps focus on the button (the list has nothing to focus)
        <div ref={pop} className="menu wide up mcp-list" role="dialog" aria-label={M.list} onMouseDown={(e) => e.preventDefault()}>
          <div className="menu-label">{M.listLabel}</div>
          <ul>
            {list.map((s, i) => (
              <li key={`${i}-${s.name}`}>
                <span className="mcp-name" title={s.name}>{s.name}</span>
                <span className="mcp-state" data-status={DATA_STATUS[s.status]}>{M.state[s.status]}</span>
              </li>
            ))}
          </ul>
          <p className="mcp-note">{M.note}</p>
        </div>
      )}
    </span>
  );
}
