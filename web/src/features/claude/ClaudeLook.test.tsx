// S15: the display pieces of Claude chats (ClaudeLook.tsx, docs/design/S15-claude-ui/spec.md): words, roles, names and
// buttons for each state. Sample model names only.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { T } from "../../copy/strings.ts";
import { EngineIcon } from "../../ui/icons.tsx";
import { ClaudeStateRow, ClosedCard, GroupLabel, ReplyBy, RestartLine, SignInCard, SwitchLine, UsageNote } from "./ClaudeLook.tsx";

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

describe("lines in the chat", () => {
  test("the switch line, the restart line and who answered say engine and model", async () => {
    await show(<><SwitchLine engine="claude" model="sample-claude" /><RestartLine /><ReplyBy engine="codex" model="sample-codex" /></>);
    const [sw, re] = $$("[role=separator]");
    expect(sw.textContent).toBe("Switched to Claude · sample-claude");
    expect(re.textContent).toBe("Claude restarted · history resent");
    expect($(".by")!.textContent).toBe("Codex · sample-codex");
    expect($(".by svg")!.getAttribute("aria-hidden")).toBe("true"); // the words say it
  });

  test("the usage note names the engine and is said once, politely", async () => {
    await show(<UsageNote engine="claude" />);
    expect($(".hint")!.textContent).toBe(T.switch.usage("Claude"));
    expect($(".hint")!.getAttribute("aria-live")).toBe("polite");
  });
});

describe("closed cards", () => {
  test.each(["lost", "stopfail", "full"] as const)("%s is an alert with its fixed words and no button", async (why) => {
    await show(<ClosedCard why={why} />);
    expect($(".err")!.getAttribute("role")).toBe("alert");
    expect($(".err")!.classList.contains("calm")).toBe(false);
    expect($("h2")!.textContent).toBe(T.claude.closed[why].title);
    expect($("p")!.textContent).toBe(T.claude.closed[why].body);
    expect($("h2 svg")).not.toBeNull();
    expect($("button")).toBeNull();
  });

  test("idle is calm: a status with no icon and no red line", async () => {
    await show(<ClosedCard why="idle" />);
    expect($(".err")!.getAttribute("role")).toBe("status");
    expect($(".err")!.classList.contains("calm")).toBe(true);
    expect($("h2 svg")).toBeNull();
  });
});

describe("sign-in card", () => {
  const calls: string[] = [];
  const card = (phase: "ready" | "waiting" | "failed", inChat: boolean) =>
    <SignInCard phase={phase} inChat={inChat} onSignIn={() => calls.push("in")} onCancel={() => calls.push("cancel")} onNotNow={() => calls.push("not now")} />;
  beforeEach(() => void calls.splice(0));
  const buttons = () => $$("button").map((b) => b.textContent);

  test("new chat, ready: one button that signs in", async () => {
    await show(card("ready", false));
    expect($("p")!.textContent).toBe(T.claude.signIn.body);
    expect(buttons()).toEqual(["Sign in with browser"]);
    await click($("button")!);
    expect(calls).toEqual(["in"]);
  });

  test("in a chat with messages: it says the chat stays on Codex, and Not now calls back", async () => {
    await show(card("ready", true));
    expect($("p")!.textContent).toContain(T.claude.signIn.bodyInChat);
    expect(buttons()).toEqual(["Sign in with browser", "Not now"]);
    await click($$("button")[1]);
    expect(calls).toEqual(["not now"]);
  });

  test("waiting: the sign-in button waits (aria-disabled, does nothing) and Cancel calls back", async () => {
    await show(card("waiting", true));
    expect($("p")!.textContent).toBe(T.claude.signIn.waitingBody);
    expect(buttons()).toEqual(["Waiting for the browser…", "Cancel"]);
    expect($$("button")[0].getAttribute("aria-disabled")).toBe("true");
    await click($$("button")[0]);
    await click($$("button")[1]);
    expect(calls).toEqual(["cancel"]);
  });

  test("failed: the fixed line, never the CLI's own text, and the button again", async () => {
    await show(card("failed", false));
    expect($(".sign-err")!.textContent).toBe(T.claude.signIn.failed);
    expect(buttons()).toEqual(["Sign in with browser"]);
  });
});

describe("the picker's Claude group", () => {
  test("the group heading is hidden from screen readers (the rows say enough) and is not focusable", async () => {
    await show(<GroupLabel engine="claude" />);
    expect($(".menu-label")!.textContent).toBe("Claude");
    expect($(".menu-label")!.getAttribute("aria-hidden")).toBe("true");
    expect($(".menu-label")!.tabIndex).toBe(-1);
  });

  test.each([["out", false], ["failed", false], ["downloading", true], ["folder", true]] as const)("%s row: its words; disabled is %s", async (state, off) => {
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
