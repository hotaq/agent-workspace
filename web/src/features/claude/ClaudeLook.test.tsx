// S15: the display pieces of Claude chats (ClaudeLook.tsx, docs/design/S15-claude-ui/spec.md): words, roles, names and
// buttons for each state.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { T } from "../../copy/strings.ts";
import { EngineIcon } from "../../ui/icons.tsx";
import { ClaudeEmpty, ClaudeStateRow, ClosedCard, GroupLabel, SignInCard } from "./ClaudeLook.tsx";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
let host: HTMLDivElement;
const $ = (sel: string) => host.querySelector<HTMLElement>(sel);
const $$ = (sel: string) => [...host.querySelectorAll<HTMLElement>(sel)];
const show = async (el: React.ReactNode) => act(async () => root.render(el));
const click = async (el: HTMLElement) => act(async () => el.click());

beforeEach(() => {
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
});
afterEach(async () => {
  await act(async () => root.unmount());
  host.remove();
});

describe("engine icon", () => {
  test("in a list row it is an image named by the engine; beside text it is hidden from screen readers", async () => {
    await show(<><EngineIcon engine="codex" name={T.engine.codex} /><EngineIcon engine="claude" name={T.engine.claude} /><EngineIcon engine="claude" /></>);
    const [codex, claude, quiet] = $$("svg");
    expect(codex.getAttribute("role")).toBe("img");
    expect(codex.getAttribute("aria-label")).toBe("Codex");
    expect(claude.getAttribute("aria-label")).toBe("Claude");
    expect(quiet.getAttribute("aria-hidden")).toBe("true");
    expect(quiet.getAttribute("role")).toBeNull();
    // 16 px like the app's other line icons (.ico), so a row keeps its height
    for (const s of $$("svg")) expect(s.getAttribute("class")).toBe("ico eng");
    expect(codex.innerHTML).not.toBe(claude.innerHTML);
  });
});

describe("closed cards", () => {
  test.each(["lost", "stopfail", "full"] as const)("%s: its fixed words, an alert, and New chat only when the chat can't go on", async (why) => {
    let news = 0;
    await show(<ClosedCard why={why} onNewChat={() => news++} />);
    expect($(".err")!.getAttribute("role")).toBe("alert");
    expect($("h2 svg")).not.toBeNull();
    expect($("h2")!.textContent).toBe(T.claude.closed[why].title);
    expect($("p")!.textContent).toBe(T.claude.closed[why].body);
    expect($$("button").map((b) => b.textContent)).toEqual(why === "lost" ? [T.list.newChat] : []);
    for (const b of $$("button")) await click(b);
    expect(news).toBe(why === "lost" ? 1 : 0);
  });

  test("the words promise only what happens: a new chat when it can't go on, else send again; nothing is lost at quit", () => {
    const { lost, stopfail, full } = T.claude.closed;
    expect(lost.body).toContain("Start a new chat");
    expect(stopfail.body).toContain("Send a message");
    expect(full.body).toContain("Send again");
    expect(JSON.stringify(T.claude)).not.toContain("until you quit");
  });
});

test("an empty Claude chat says text only, and saved on this Mac", async () => {
  await show(<ClaudeEmpty />);
  expect($$("p").map((p) => p.textContent)).toEqual([T.claude.emptyTextOnly, T.emptySaved]);
});

test("an empty Claude chat in a folder: the old words, or copy A when this build runs commands", async () => {
  await show(<ClaudeEmpty folder="demo" />);
  expect($$("p")[0].textContent).toBe(T.folder.emptyFolderClaude("demo"));
  await show(<ClaudeEmpty folder="demo" commands />);
  expect($$("p")[0].textContent).toBe(T.folder.emptyFolderClaudeCommands("demo"));
  // not answered yet: no folder line at all (it would change a moment later); the title and the saved line stay
  await show(<ClaudeEmpty folder="demo" commands={null} />);
  expect($$("p").map((p) => p.textContent)).toEqual([T.emptySaved]);
  // no folder: text only, whatever the build
  await show(<ClaudeEmpty commands />);
  expect($$("p")[0].textContent).toBe(T.claude.emptyTextOnly);
  await show(<ClaudeEmpty commands={null} />);
  expect($$("p")[0].textContent).toBe(T.claude.emptyTextOnly);
});

describe("sign-in card", () => {
  const S = T.claude.signIn;
  test.each([
    ["ready", S.body, null, [S.button], ["in"]],
    ["waiting", S.waitingBody, null, [S.waiting, S.cancel], ["cancel"]], // the waiting button does nothing
    ["failed", S.body, S.failed, [S.retry], ["in"]],
    ["notKept", S.body, S.notKept, [S.retry], ["in"]],
  ] as const)("%s: its words and buttons, and nothing to paste into", async (phase, body, bad, names, does) => {
    const calls: string[] = [];
    await show(<SignInCard phase={phase} onSignIn={() => calls.push("in")} onCancel={() => calls.push("cancel")} />);
    expect($("p")!.textContent).toBe(body);
    expect($(".sign-err")?.textContent ?? null).toBe(bad);
    expect($$("button").map((b) => b.textContent)).toEqual(names);
    expect($("button")!.getAttribute("aria-disabled")).toBe(phase === "waiting" ? "true" : null);
    for (const b of $$("button")) await click(b);
    expect(calls).toEqual(does);
    expect($("input, textarea")).toBeNull();
  });
});

describe("the picker's Claude group", () => {
  test("the group heading is hidden from screen readers (the rows say enough) and is not focusable", async () => {
    await show(<GroupLabel engine="claude" />);
    expect($(".menu-label")!.textContent).toBe("Claude");
    expect($(".menu-label")!.getAttribute("aria-hidden")).toBe("true");
    expect($(".menu-label")!.tabIndex).toBe(-1);
  });

  test.each([["out", false], ["failed", false], ["downloading", true]] as const)("%s row: its words; disabled is %s", async (state, off) => {
    let acted = 0;
    await show(<ClaudeStateRow state={state} onAct={() => acted++} />);
    const row = $("button")!;
    expect(row.getAttribute("role")).toBe("menuitem");
    expect(row.textContent).toBe(T.claude.row[state].title + T.claude.row[state].note);
    expect((row as HTMLButtonElement).disabled).toBe(off);
    expect(row.classList.contains("bad")).toBe(state === "failed");
    await click(row);
    expect(acted).toBe(off ? 0 : 1);
  });
});
