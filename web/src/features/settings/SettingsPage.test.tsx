// S27 PR 2: the Settings page (MCP servers) against a small stand-in for the Rust mcp_* commands. Sample data only.
// What matters most: a saved value never reaches the screen or a reply, and Toggle, Remove, Undo and edit info send a
// name and nothing else.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import type { Api } from "../chat/chat.ts";
import { click, key, mountShell, fakeHub, dom, useHarness } from "../../lib/test/chat-harness.tsx";
import { REFRESH_MS, SettingsPage, UNDO_MS } from "./SettingsPage.tsx";
import { S } from "../../copy/settings.ts";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const SECRET = "sample-secret-value-123";
type Srv = { name: string; status: string; why?: string; env: { name: string; set: boolean }[] };

function backend(initial: Srv[] = [
  { name: "demo-notes", status: "running", env: [{ name: "DEMO_API_KEY", set: true }] },
  { name: "demo-weather", status: "off", env: [] },
  { name: "demo-files", status: "failed", why: "start", env: [] },
]) {
  const calls: [string, Record<string, unknown>][] = [];
  const st = { list: initial, removed: new Map<string, { at: number; s: Srv }>(), fail: new Map<string, unknown>() };
  const view = () => st.list.map(({ name, status, why }) => (why ? { name, status, why } : { name, status }));
  const api: Api = {
    listen: async () => () => {},
    invoke: async <T,>(cmd: string, args: Record<string, unknown> = {}): Promise<T> => {
      calls.push([cmd, args]);
      if (st.fail.has(cmd)) throw st.fail.get(cmd);
      const name = String(args.name);
      switch (cmd) {
        case "mcp_servers_list": return view() as T;
        case "mcp_server_edit_info": return st.list.find((s) => s.name === name)!.env as T;
        case "mcp_server_save": {
          const input = args.input as { name: string; edit: string | null; env: { name: string; value: string | null }[] };
          const old = st.list.find((s) => s.name === input.edit);
          const env = input.env.map((e) => ({ name: e.name, set: e.value !== null || !!old?.env.find((o) => o.name === e.name)?.set }));
          if (old) Object.assign(old, { name: input.name, env });
          else st.list.push({ name: input.name, status: "on", env });
          return view() as T;
        }
        case "mcp_server_toggle": st.list.find((s) => s.name === name)!.status = args.on ? "on" : "off"; return view() as T;
        case "mcp_server_remove": {
          const i = st.list.findIndex((s) => s.name === name);
          st.removed.set(name, { at: i, s: st.list[i]! });
          st.list.splice(i, 1);
          return view() as T;
        }
        case "mcp_server_undo": {
          const r = st.removed.get(name)!;
          st.list.splice(r.at, 0, r.s);
          st.removed.delete(name);
          return view() as T;
        }
        case "mcp_server_forget": st.removed.delete(name); return undefined as T;
        default: return undefined as T;
      }
    },
  };
  return { api, calls, st, count: (cmd: string) => calls.filter(([c]) => c === cmd).length, last: (cmd: string) => calls.filter(([c]) => c === cmd).at(-1)?.[1] };
}

let root: Root;
let host: HTMLDivElement;
let closed: boolean[];
const $ = <T extends Element = HTMLElement>(sel: string) => host.querySelector<T>(sel);
const $$ = (sel: string) => [...host.querySelectorAll<HTMLElement>(sel)];
const btn = (label: string) => $$("button").find((b) => b.textContent === label || b.getAttribute("aria-label") === label) ?? null;
const flush = async () => { for (let i = 0; i < 4; i++) await act(async () => {}); };
async function mount(api: Api) {
  await act(async () => root.render(<SettingsPage api={api} behind={false} onClose={(r) => void closed.push(r)} />));
  await flush();
}
async function text(el: HTMLInputElement | HTMLTextAreaElement, value: string) {
  const proto = el instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
  const set = Object.getOwnPropertyDescriptor(proto, "value")!.set!;
  await act(async () => { set.call(el, value); el.dispatchEvent(new Event("input", { bubbles: true })); });
}
const names = () => $$(".srv .nm").map((e) => e.textContent);
const field = (label: string) => $$(".srv-form .fld").find((f) => f.querySelector("label")?.textContent === label)!.querySelector<HTMLInputElement | HTMLTextAreaElement>("input, textarea")!;

beforeEach(() => {
  closed = [];
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
});
afterEach(async () => {
  await act(async () => root.unmount());
  host.remove();
  vi.useRealTimers();
});

describe("the list", () => {
  test("shows each server's name and status, and why one failed, in fixed words", async () => {
    const b = backend();
    await mount(b.api);
    expect(names()).toEqual(["demo-notes", "demo-weather", "demo-files"]);
    expect($$(".srv .st[data-status]").map((e) => e.textContent)).toEqual(["Running", "Off", "Failed"]);
    expect(host.textContent).toContain(S.mcp.why.start);
    expect($$(".sw").map((e) => e.getAttribute("aria-checked"))).toEqual(["true", "false", "true"]);
    expect(b.calls).toEqual([["mcp_servers_list", {}]]);
  });

  test("an empty list says so and offers Add a server", async () => {
    await mount(backend([]).api);
    expect($(".srv-empty")!.textContent).toBe(S.mcp.empty);
    expect(btn(S.mcp.add)).not.toBeNull();
  });

  test("the list is read again every few seconds, so Running and Failed follow the chats", async () => {
    vi.useFakeTimers();
    const b = backend();
    await mount(b.api);
    b.st.list[1]!.status = "running";
    await act(async () => void vi.advanceTimersByTime(REFRESH_MS));
    await flush();
    expect($$(".srv .st[data-status]").map((e) => e.textContent)).toEqual(["Running", "Running", "Failed"]);
  });

  test("a list that cannot be read says so instead of an empty list", async () => {
    const b = backend();
    b.st.fail.set("mcp_servers_list", { kind: "other" });
    await mount(b.api);
    expect($("[role=alert]")!.textContent).toContain(S.mcp.loadFailed);
    expect($(".srv-empty")).toBeNull();
    // the title and the lead stay; Try again reads the list again, as Memory's does
    expect($("h2")!.textContent).toBe(S.mcp.title);
    expect($(".mem-lead")!.textContent).toBe(S.mcp.lead);
    b.st.fail.delete("mcp_servers_list");
    await click(btn(S.mcp.retry));
    await flush();
    expect(names()).toEqual(["demo-notes", "demo-weather", "demo-files"]);
    expect($("[role=alert]")).toBeNull();
  });

  test("a change that fails is said under the lead, above the list, never above the title", async () => {
    const b = backend();
    b.st.fail.set("mcp_server_toggle", { kind: "other" });
    await mount(b.api);
    await click(btn(S.mcp.use("demo-weather")));
    const note = $("[role=alert]")!;
    expect(note.textContent).toBe(S.mcp.error.other);
    expect(note.previousElementSibling).toBe($(".mem-lead"));
    expect(note.nextElementSibling).toBe($(".srv-list"));
  });

  test("on/off sends the name and the wanted state only", async () => {
    const b = backend();
    await mount(b.api);
    await click(btn(S.mcp.use("demo-weather")));
    expect(b.last("mcp_server_toggle")).toEqual({ name: "demo-weather", on: true });
    expect($$(".sw")[1]!.getAttribute("aria-checked")).toBe("true");
    await click(btn(S.mcp.use("demo-weather")));
    expect(b.last("mcp_server_toggle")).toEqual({ name: "demo-weather", on: false });
  });
});

describe("adding", () => {
  test("has no choice of kind and sends the program, its arguments and the variables once; the form is then empty", async () => {
    const b = backend([]);
    await mount(b.api);
    await click(btn(S.mcp.add));
    expect($(".srv-form")).not.toBeNull();
    expect(host.textContent).not.toContain("Web address");
    expect($("[aria-label='How it runs']")).toBeNull();
    expect(btn(S.mcp.addServer)!.hasAttribute("disabled")).toBe(true);
    await text(field("Name"), "demo-notes");
    await text(field("Program"), "/usr/local/bin/demo-notes");
    await text(field("Arguments"), "--stdio\n\n--quiet");
    await click(btn(S.mcp.addVar));
    await text($<HTMLInputElement>("input[aria-label='Name']")!, "DEMO_API_KEY");
    const value = $<HTMLInputElement>("input[aria-label='Value']")!;
    expect(value.type).toBe("password");
    await text(value, SECRET);
    await click(btn(S.mcp.addServer));
    await flush();
    expect(b.last("mcp_server_save")).toEqual({
      input: { name: "demo-notes", edit: null, program: "/usr/local/bin/demo-notes", args: ["--stdio", "--quiet"], env: [{ name: "DEMO_API_KEY", value: SECRET }] },
    });
    expect($(".srv-form")).toBeNull();
    expect(names()).toEqual(["demo-notes"]);
    expect(host.textContent).not.toContain(SECRET);
    expect(document.activeElement).toBe(btn(S.mcp.add));
    // opening the form again shows nothing of the last one
    await click(btn(S.mcp.add));
    expect(field("Name").value).toBe("");
    expect(field("Program").value).toBe("");
    expect($$(".kv")).toHaveLength(0);
  });

  test("a refused program or name is said under its field, with fixed words, and what was typed stays", async () => {
    const b = backend([]);
    b.st.fail.set("mcp_server_save", { kind: "program_missing", message: "SECRET english text" });
    await mount(b.api);
    await click(btn(S.mcp.add));
    await text(field("Name"), "demo-notes");
    await text(field("Program"), "/nowhere");
    await click(btn(S.mcp.addServer));
    await flush();
    expect($$(".fld .field-err").map((e) => e.textContent)).toEqual([S.mcp.error.program_missing]);
    expect(host.textContent).not.toContain("SECRET english text");
    expect(field("Program").value).toBe("/nowhere");
    b.st.fail.set("mcp_server_save", { kind: "name_taken", message: "x" });
    await click(btn(S.mcp.addServer));
    await flush();
    expect($$(".fld .field-err").map((e) => e.textContent)).toEqual([S.mcp.error.name_taken]);
  });

  test("a shell as the program is said under Program, in Thoth's words", async () => {
    const b = backend([]);
    b.st.fail.set("mcp_server_save", { kind: "program_shell", message: "a shell is not a server" });
    await mount(b.api);
    await click(btn(S.mcp.add));
    await text(field("Name"), "demo-notes");
    await text(field("Program"), "/bin/sh");
    await click(btn(S.mcp.addServer));
    await flush();
    expect($$(".fld .field-err").map((e) => e.textContent)).toEqual([S.mcp.error.program_shell]);
    expect(S.mcp.error.program_shell).toBe("Thoth doesn’t run a shell. Use the server’s own program.");
    expect(host.textContent).not.toContain("a shell is not a server");
  });

  test("not confirmed on the Mac, too many servers, a variable Thoth does not pass and an unknown error are said above the buttons", async () => {
    const b = backend([]);
    await mount(b.api);
    await click(btn(S.mcp.add));
    await text(field("Name"), "demo-notes");
    await text(field("Program"), "/usr/local/bin/demo-notes");
    for (const [kind, words] of [["declined", S.mcp.error.declined], ["wait", S.mcp.error.wait], ["too_many", S.mcp.error.too_many], ["var_not_allowed", S.mcp.error.var_not_allowed], ["weird", S.mcp.error.other], ["bot_unsafe", S.mcp.error.bot_unsafe]]) {
      b.st.fail.set("mcp_server_save", { kind, message: "x" });
      await click(btn(S.mcp.addServer));
      await flush();
      expect($(".srv-form > .field-err")!.textContent).toBe(words);
    }
    expect(S.mcp.error.too_many).toBe("You can have up to 8 servers. Remove one to add another.");
    expect(S.mcp.error.wait).toBe("Not saved. Wait a few seconds, then save again.");
    // I24: a refused bots.json has its own words, and what was typed stays
    expect(S.mcp.error.bot_unsafe).toBe("Bot settings can’t be read, so the server list can’t change until that’s fixed. You can still turn a server off.");
    expect([field("Name").value, field("Program").value]).toEqual(["demo-notes", "/usr/local/bin/demo-notes"]);
  });

  test("a variable with a name but no value cannot be saved", async () => {
    await mount(backend([]).api);
    await click(btn(S.mcp.add));
    await text(field("Name"), "demo-notes");
    await text(field("Program"), "/usr/local/bin/demo-notes");
    await click(btn(S.mcp.addVar));
    await text($<HTMLInputElement>("input[aria-label='Name']")!, "DEMO_API_KEY");
    expect(btn(S.mcp.addServer)!.hasAttribute("disabled")).toBe(true);
    await text($<HTMLInputElement>("input[aria-label='Value']")!, "x");
    expect(btn(S.mcp.addServer)!.hasAttribute("disabled")).toBe(false);
  });
});

describe("editing", () => {
  test("asks for the names only; a saved variable is 'set' with Replace and its value is nowhere on the screen", async () => {
    const b = backend();
    await mount(b.api);
    await click(btn(S.mcp.edit("demo-notes")));
    await flush();
    expect(b.last("mcp_server_edit_info")).toEqual({ name: "demo-notes" });
    expect($$(".set .k").map((e) => e.textContent)).toEqual(["Program and arguments", "DEMO_API_KEY"]);
    expect($$(".set .v").map((e) => e.textContent)).toEqual(["set", "set"]);
    expect($$("input, textarea").every((e) => !(e as HTMLInputElement).value.includes(SECRET))).toBe(true);
    expect(host.textContent).not.toContain(SECRET);
    // nothing to save yet
    expect(btn(S.mcp.save)!.hasAttribute("disabled")).toBe(true);
  });

  test("a rename keeps the saved program and variables: the save carries no program and no values", async () => {
    const b = backend();
    await mount(b.api);
    await click(btn(S.mcp.edit("demo-notes")));
    await flush();
    await text(field("Name"), "demo-notes-2");
    await click(btn(S.mcp.save));
    await flush();
    expect(b.last("mcp_server_save")).toEqual({
      input: { name: "demo-notes-2", edit: "demo-notes", program: null, args: null, env: [{ name: "DEMO_API_KEY", value: null }] },
    });
    expect(names()).toContain("demo-notes-2");
  });

  test("a refusal about the saved program is said although an edit shows no Program field", async () => {
    const b = backend();
    await mount(b.api);
    await click(btn(S.mcp.edit("demo-notes")));
    await flush();
    await text(field("Name"), "demo-notes-2");
    b.st.fail.set("mcp_server_save", { kind: "program_in_bot_folder", message: "SECRET english text" });
    await click(btn(S.mcp.save));
    await flush();
    expect($$(".srv-form [role=alert]").map((e) => e.textContent)).toEqual([S.mcp.error.program_in_bot_folder]);
    expect(host.textContent).not.toContain("SECRET english text");
  });

  test("Replace on a variable asks for a new value for that name; Replace on the program asks for the program again", async () => {
    const b = backend();
    await mount(b.api);
    await click(btn(S.mcp.edit("demo-notes")));
    await flush();
    await click(btn(S.mcp.replaceOf("DEMO_API_KEY")));
    expect($<HTMLInputElement>("input[aria-label='Name']")!.value).toBe("DEMO_API_KEY");
    await text($<HTMLInputElement>("input[aria-label='Value']")!, SECRET);
    await click(btn(S.mcp.replaceOf("Program and arguments")));
    expect(btn(S.mcp.save)!.hasAttribute("disabled")).toBe(true); // a program is needed
    await text(field("Program"), "/usr/local/bin/demo-notes");
    await click(btn(S.mcp.save));
    await flush();
    expect(b.last("mcp_server_save")).toEqual({
      input: { name: "demo-notes", edit: "demo-notes", program: "/usr/local/bin/demo-notes", args: [], env: [{ name: "DEMO_API_KEY", value: SECRET }] },
    });
  });

  test("Cancel and Esc empty the form: what was typed, a secret value too, is not there when Add opens again", async () => {
    const b = backend([]);
    await mount(b.api);
    const typed = async () => {
      await click(btn(S.mcp.add));
      await text(field("Name"), "demo-notes");
      await text(field("Program"), "/usr/local/bin/demo-notes");
      await text(field("Arguments"), "--stdio");
      await click(btn(S.mcp.addVar));
      await text($<HTMLInputElement>("input[aria-label='Name']")!, "DEMO_API_KEY");
      await text($<HTMLInputElement>("input[aria-label='Value']")!, SECRET);
    };
    for (const leave of [async () => click(btn(S.mcp.cancel)), async () => key($("input")!, { key: "Escape" })]) {
      await typed();
      await leave();
      expect($(".srv-form")).toBeNull();
      await click(btn(S.mcp.add));
      expect([field("Name").value, field("Program").value, field("Arguments").value]).toEqual(["", "", ""]);
      expect($$(".kv")).toHaveLength(0);
      expect(host.textContent).not.toContain(SECRET);
      await click(btn(S.mcp.cancel));
    }
    expect(b.count("mcp_server_save")).toBe(0);
  });

  test("Esc closes the form first and the page next; Cancel puts the focus back on the row's Edit", async () => {
    const b = backend();
    await mount(b.api);
    await click(btn(S.mcp.edit("demo-weather")));
    await flush();
    await key($("input")!, { key: "Escape" });
    expect($(".srv-form")).toBeNull();
    expect(closed).toEqual([]);
    expect(document.activeElement).toBe(btn(S.mcp.edit("demo-weather")));
    await key(btn(S.mcp.edit("demo-weather"))!, { key: "Escape" });
    expect(closed).toEqual([true]);
  });

  test("Remove server in the form removes it and leaves the form", async () => {
    const b = backend();
    await mount(b.api);
    await click(btn(S.mcp.edit("demo-weather")));
    await flush();
    await click(btn(S.mcp.removeServer));
    await flush();
    expect(b.last("mcp_server_remove")).toEqual({ name: "demo-weather" });
    expect($(".srv-form")).toBeNull();
    expect($$(".srv.gone .nm").map((e) => e.textContent)).toEqual(["demo-weather"]);
  });
});

describe("removing", () => {
  test("a removed server stays in its place as Removed with Undo; Undo sends its name and brings it back", async () => {
    const b = backend();
    await mount(b.api);
    await click(btn(S.mcp.remove("demo-weather")));
    await flush();
    expect(b.last("mcp_server_remove")).toEqual({ name: "demo-weather" });
    expect(names()).toEqual(["demo-notes", "demo-weather", "demo-files"]);
    expect($(".srv.gone .st")!.textContent).toBe(S.mcp.removed);
    await click(btn(S.mcp.undo));
    await flush();
    expect(b.last("mcp_server_undo")).toEqual({ name: "demo-weather" });
    expect($(".srv.gone")).toBeNull();
    expect(names()).toEqual(["demo-notes", "demo-weather", "demo-files"]);
  });

  test("after a few seconds Undo goes and Rust is told to forget the server", async () => {
    vi.useFakeTimers();
    const b = backend();
    await mount(b.api);
    await click(btn(S.mcp.remove("demo-weather")));
    await flush();
    await act(async () => void vi.advanceTimersByTime(UNDO_MS + 1));
    await flush();
    expect(b.last("mcp_server_forget")).toEqual({ name: "demo-weather" });
    expect($(".srv.gone")).toBeNull();
    expect(names()).toEqual(["demo-notes", "demo-files"]);
  });

  test("closing the page forgets servers that could still be undone", async () => {
    const b = backend();
    await mount(b.api);
    await click(btn(S.mcp.remove("demo-weather")));
    await flush();
    await act(async () => root.unmount());
    expect(b.last("mcp_server_forget")).toEqual({ name: "demo-weather" });
    root = createRoot(host);
  });

  test("an Undo that Rust refuses says it in fixed words", async () => {
    const b = backend();
    await mount(b.api);
    await click(btn(S.mcp.remove("demo-weather")));
    await flush();
    b.st.fail.set("mcp_server_undo", { kind: "name_taken", message: "x" });
    await click(btn(S.mcp.undo));
    await flush();
    expect($("[role=alert]")!.textContent).toBe(S.mcp.error.name_taken);
  });
});

describe("in the app", () => {
  useHarness();
  async function chunkLoaded(hub: { has: (cmd: string) => boolean }) {
    for (let i = 0; i < 200 && !hub.has("mcp_servers_list"); i++) await act(async () => void (await new Promise((r) => setTimeout(r, 10))));
    expect(hub.has("mcp_servers_list")).toBe(true);
  }
  const boot = async (allowClaude: boolean) => {
    const hub = fakeHub();
    const app = await mountShell(hub, undefined, allowClaude);
    await hub.resolve("chat_list", undefined, { chats: [], next: null });
    await hub.resolve("chat_new");
    await hub.resolve("chat_folders", undefined, { chats: [], partial: false });
    return { hub, ...dom(app) };
  };

  test("the Settings button is there where Claude is allowed, opens the page, and Close returns the focus to it", async () => {
    const { $, hub } = await boot(true);
    const button = $<HTMLButtonElement>("button[aria-label='Settings']")!;
    await click(button);
    await chunkLoaded(hub);
    await hub.resolve("mcp_servers_list", undefined, [{ name: "demo-notes", status: "on" }]);
    expect($("section.settings")).not.toBeNull();
    expect(button.getAttribute("aria-current")).toBe("page");
    await click($(".memory-entry[aria-label='Memory']"));
    expect($("section.settings")).toBeNull();
    expect($("section.mem")).not.toBeNull();
    await click(button);
    expect($("section.mem:not(.settings)")).toBeNull();
    await hub.resolve("mcp_servers_list", undefined, []);
    await click($(".settings .memory-close"));
    expect($("section.settings")).toBeNull();
    expect(document.activeElement).toBe(button);
  });

  test("there is no Settings button where Claude is not allowed", async () => {
    const { $ } = await boot(false);
    expect($("button[aria-label='Settings']")).toBeNull();
  });
});
