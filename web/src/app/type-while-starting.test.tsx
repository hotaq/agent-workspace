// You can type and send while Codex still starts (or a saved chat opens): the message shows as yours, waiting, and goes
// to Codex once the chat is ready. A fake Tauri stands in for Rust; never real Codex.
import { act } from "react";
import { createRoot } from "react-dom/client";
import { describe, expect, test, vi } from "vitest";
import { ChatPane } from "./ChatPane.tsx";
import { T } from "../copy/strings.ts";
import type { HistoryTurn } from "../features/chat/chat.ts";
import { click, dom, fakeHub, key, mountShell, roots, row, send, shell, type, useHarness } from "../lib/test/chat-harness.tsx";

useHarness();

/** A window whose new chat is still starting (chat_new not answered) */
async function starting(rows = [row("a", 0, "Old A"), row("b", 1, "Old B")]) {
  const hub = fakeHub();
  const host = await mountShell(hub);
  await hub.resolve("chat_list", undefined, { chats: rows, next: null });
  return { hub, host, ...dom(host) };
}
const youOf = (pane: Element | null) => [...pane!.querySelectorAll(".you")].map((e) => e.textContent);
const sends = (hub: ReturnType<typeof fakeHub>) => hub.calls.filter(([c]) => c === "chat_send").map(([, a]) => a);

describe("type while Codex starts", () => {
  test("a new chat takes text at once; Send shows it as yours, waiting, and Codex gets it once, when ready", async () => {
    const { hub, pane, boxOf } = await starting();
    expect(boxOf().disabled).toBe(false);
    expect(boxOf().placeholder).toBe(T.placeholder.ready);
    await send(boxOf(), "hello");
    expect(sends(hub)).toEqual([]); // not before the chat exists
    expect(boxOf().value).toBe("");
    expect(youOf(pane())).toEqual([`${T.you}hello`]);
    expect(pane()!.querySelector(".wait")).not.toBeNull();
    expect(pane()!.querySelector(".blank")).toBeNull(); // the empty screen's "starting" line is gone
    // one message waits: a second one stays in the box, Send is off, Enter does nothing
    await type(boxOf(), "second");
    expect(pane()!.querySelector<HTMLButtonElement>("button.send")!.disabled).toBe(true);
    await key(boxOf(), { key: "Enter" });
    expect(boxOf().value).toBe("second");
    expect(youOf(pane())).toEqual([`${T.you}hello`]);
    await hub.resolve("chat_new");
    expect(sends(hub)).toEqual([{ text: "hello", chat: "made-1" }]); // once, to its own chat
    expect(youOf(pane())).toEqual([`${T.you}hello`]); // the same one message, now running
    expect(boxOf().value).toBe("second");
    await hub.resolve("chat_send", "made-1");
    expect(sends(hub)).toHaveLength(1);
  });

  test("starting fails: the message is back in the box, not sent, not shown twice, and not sent after a later start", async () => {
    const { hub, pane, boxOf } = await starting();
    await send(boxOf(), "keep me");
    await type(boxOf(), "keep me too"); // typed after: it stays below the returned message
    await hub.reject("chat_new", undefined, "not_installed");
    expect(youOf(pane())).toEqual([]);
    expect(boxOf().value).toContain("keep me");
    expect(boxOf().value).toContain("keep me too");
    expect(sends(hub)).toEqual([]);
    expect(pane()!.querySelector("[role=alert]")).not.toBeNull();
    // starting again works and sends nothing by itself
    await click(pane()!.querySelector("[role=alert] button"));
    await hub.resolve("chat_new");
    expect(sends(hub)).toEqual([]);
    expect(youOf(pane())).toEqual([]);
    expect(boxOf().value).toContain("keep me");
  });

  test("a saved chat that is still opening: the message waits for its history, shows after it, and goes to that chat only", async () => {
    const { hub, pane, boxOf, rowOf } = await shell([row("a", 0, "Old A"), row("b", 1, "Old B")]);
    await click(rowOf("Old A"));
    expect(boxOf("a").disabled).toBe(false);
    await send(boxOf("a"), "next question");
    expect(sends(hub)).toEqual([]);
    expect(youOf(pane("a"))).toEqual([`${T.you}next question`]);
    // another chat opens and answers while "a" is still opening: nothing of "a" shows or goes there
    await click(rowOf("Old B"));
    await hub.resolve("chat_open", "b");
    expect(sends(hub)).toEqual([]);
    expect(youOf(pane("b"))).toEqual([]);
    expect(boxOf("b").value).toBe("");
    const turns: HistoryTurn[] = [{ status: "completed", items: [{ kind: "user", text: "q1" }, { kind: "answer", text: "a1" }] }];
    await hub.resolve("chat_open", "a", { chat: "a", loaded: false, turns, lastTurn: 1 });
    expect(sends(hub)).toEqual([{ text: "next question", chat: "a" }]);
    expect(hub.calls.filter(([c, a]) => c === "chat_release" && a?.chat === "a")).toEqual([]); // hidden, yet never let go with a message to send
    expect(youOf(pane("a"))).toEqual([`${T.you}q1`, `${T.you}next question`]); // the history first, your message after it
    expect(youOf(pane("b"))).toEqual([]);
  });

  test("leaving a new chat that still starts keeps its waiting message: it goes to that chat once, when ready", async () => {
    const { hub, pane, boxOf, rowOf, newRow } = await starting();
    await send(boxOf(), "do not lose me");
    await click(rowOf("Old A"));
    expect(youOf(pane("a"))).toEqual([]);
    await hub.resolve("chat_new"); // ready while hidden
    expect(sends(hub)).toEqual([{ text: "do not lose me", chat: "made-1" }]);
    expect(hub.count("chat_release")).toBe(0);
    await click(newRow());
    expect(youOf(pane("made-1"))).toEqual([`${T.you}do not lose me`]);
    expect(sends(hub)).toHaveLength(1);
  });

  test("leaving a new chat whose start then fails keeps the text: New chat goes back to it", async () => {
    const { hub, pane, boxOf, rowOf, newRow } = await starting();
    await send(boxOf(), "still here");
    await click(rowOf("Old A"));
    await hub.reject("chat_new", undefined, "not_installed");
    await click(newRow());
    expect(boxOf().value).toBe("still here");
    expect(youOf(pane())).toEqual([]);
    expect(sends(hub)).toEqual([]);
  });

  test("a chat that could not open gives the message back and sends nothing", async () => {
    const { hub, pane, boxOf, rowOf } = await shell([row("a", 0, "Old A")]);
    await click(rowOf("Old A"));
    await send(boxOf("a"), "lost?");
    await hub.reject("chat_open", "a", "missing");
    expect(boxOf("a").disabled).toBe(true); // the open error: the box stays off, as before
    expect(boxOf("a").value).toBe("lost?");
    expect(youOf(pane("a"))).toEqual([]);
    expect(sends(hub)).toEqual([]);
  });

  test("a window that goes away keeps the waiting message as the chat's draft; nothing is sent", async () => {
    const hub = fakeHub();
    const host = document.createElement("div");
    document.body.append(host);
    const root = createRoot(host);
    roots.push({ root, host });
    const onKeep = vi.fn();
    const onSent = vi.fn();
    await act(async () => root.render(<ChatPane api={hub.api} hooks={{ onKeep, onSent }} />));
    const box = host.querySelector("textarea")!;
    await send(box, "waiting text");
    await type(box, "typed after");
    expect(onSent).not.toHaveBeenCalled(); // the list learns of the message when it is really sent
    await act(async () => root.unmount());
    expect(onKeep).toHaveBeenCalledWith("waiting text\ntyped after");
    expect(sends(hub)).toEqual([]);
    roots.splice(roots.findIndex((r) => r.root === root), 1);
    host.remove();
  });

  test("a waiting message keeps the pane busy: the list never drops it as an idle chat, and the list hears of the message only when it is sent", async () => {
    const hub = fakeHub();
    const host = document.createElement("div");
    document.body.append(host);
    const root = createRoot(host);
    roots.push({ root, host });
    const onQuiet = vi.fn();
    await act(async () => root.render(<ChatPane api={hub.api} hooks={{ onQuiet }} />));
    const box = host.querySelector("textarea")!;
    await send(box, "x");
    expect(onQuiet).not.toHaveBeenCalledWith(true); // a waiting message is never dropped with an idle chat
    await hub.resolve("chat_start", undefined, { chat: "c", loaded: false, turns: [], lastTurn: 0 });
    expect(sends(hub)).toEqual([{ text: "x", chat: undefined }]);
    expect(onQuiet).not.toHaveBeenCalledWith(true); // nor in the moment between ready and the send
  });
});

// #129: the chat is ready before the sign-in check ends
async function sentWhileStarting() {
  const hub = fakeHub();
  const host = await mountShell(hub);
  await hub.resolve("chat_list", undefined, { chats: [], next: null });
  const d = dom(host);
  await send(d.boxOf(), "hello");
  expect(hub.count("chat_send")).toBe(0);
  await hub.resolve("chat_new"); // ready; the account check is still running
  expect(hub.has("chat_check_account")).toBe(true);
  expect(hub.count("chat_send")).toBe(1);
  return { hub, ...d };
}

describe("send while starting, ready before the sign-in check", () => {
  test("signed in: the message goes once and shows once", async () => {
    const { hub, pane } = await sentWhileStarting();
    await hub.resolve("chat_check_account");
    await hub.resolve("chat_send", "made-1");
    expect(youOf(pane())).toEqual([`${T.you}hello`]);
    expect(hub.count("chat_send")).toBe(1);
  });

  test.each(["account first", "send first"])("signed out (%s): login card, text back in the box, not sent again after Try again", async (order) => {
    const { hub, pane, boxOf } = await sentWhileStarting();
    if (order === "account first") await hub.reject("chat_check_account", undefined, "not_signed_in");
    await hub.reject("chat_send", "made-1", "not_signed_in");
    if (order === "send first") await hub.reject("chat_check_account", undefined, "not_signed_in");
    expect(pane()!.querySelector(".err code")!.textContent).toBe("codex login");
    expect(youOf(pane())).toEqual([]);
    expect(boxOf().value).toBe("hello");
    await click(pane()!.querySelector(".err button"));
    await hub.resolve("chat_open", "made-1");
    await hub.resolve("chat_check_account");
    expect(hub.count("chat_send")).toBe(1);
    expect(boxOf().value).toBe("hello");
  });

  test.each(["account first", "send first"])("Stop before the check ends (%s): login card, text back once", async (order) => {
    const { hub, pane, boxOf } = await sentWhileStarting();
    await click(pane()!.querySelector("button.stop"));
    if (order === "account first") await hub.reject("chat_check_account", undefined, "not_signed_in");
    await hub.reject("chat_send", "made-1", "not_sent");
    if (order === "send first") await hub.reject("chat_check_account", undefined, "not_signed_in");
    expect(pane()!.querySelector(".err code")!.textContent).toBe("codex login");
    expect(boxOf().value).toBe("hello");
    expect(hub.count("chat_send")).toBe(1);
  });

  test("a saved chat that was opening: same path, signed out gives the text back after its history", async () => {
    const { hub, pane, boxOf, rowOf } = await shell([row("a", 0, "Old A")]);
    await hub.resolve("chat_check_account");
    await click(rowOf("Old A"));
    await send(boxOf("a"), "next");
    await hub.resolve("chat_open", "a", { chat: "a", loaded: false, turns: [{ status: "completed", items: [{ kind: "user", text: "q1" }] }], lastTurn: 1 });
    expect(hub.count("chat_send")).toBe(1);
    await hub.reject("chat_check_account", "a", "not_signed_in");
    await hub.reject("chat_send", "a", "not_signed_in");
    expect(youOf(pane("a"))).toEqual([`${T.you}q1`]);
    expect(boxOf("a").value).toBe("next");
  });

  test("signed out while you are in another chat: the text waits in the new chat, sent only once", async () => {
    const { hub, pane, boxOf, rowOf, newRow } = await starting();
    await send(boxOf(), "hello");
    await click(rowOf("Old A"));
    await hub.resolve("chat_new");
    await hub.reject("chat_check_account", "made-1", "not_signed_in");
    await hub.reject("chat_send", "made-1", "not_signed_in");
    await click(newRow());
    expect(boxOf().value).toBe("hello");
    expect(youOf(pane())).toEqual([]);
    expect(hub.count("chat_send")).toBe(1);
  });
});

describe("resend guard while Codex restarts", () => {
  test("typing and pressing Enter while restarting to resend keeps the draft in the box, never duplicates Waiting for reply, and sends the resend once", async () => {
    const { hub, pane, boxOf } = await shell([]);
    await hub.resolve("chat_check_account");
    await send(boxOf(), "first");
    await hub.reject("chat_send", "made-1", "timeout");
    await click(pane()!.querySelector(".act"));
    await hub.reject("chat_send", "made-1", "closed");
    expect(hub.count("chat_open")).toBe(1);
    expect(hub.count("chat_send")).toBe(2);
    expect(pane()!.querySelectorAll(".wait")).toHaveLength(0);

    // While Codex restarts for the resend, typing is kept in the box and cannot queue a second waiting turn.
    await type(boxOf(), "second");
    expect(pane()!.querySelector<HTMLButtonElement>("button.send")!.disabled).toBe(true);
    await key(boxOf(), { key: "Enter" });
    expect(boxOf().value).toBe("second");
    expect(pane()!.querySelectorAll(".wait")).toHaveLength(0);

    await hub.resolve("chat_open", "made-1");
    expect(sends(hub)).toEqual([
      { text: "first", chat: "made-1" },
      { text: "first", chat: "made-1" },
      { text: "first", chat: "made-1" },
    ]);
    expect(youOf(pane())).toEqual([`${T.you}first`, `${T.you}first`]);
    expect(pane()!.querySelectorAll(".wait")).toHaveLength(1);
    expect(boxOf().value).toBe("second");

    await hub.resolve("chat_send", "made-1");
    expect(boxOf().value).toBe("second");
    await click(pane()!.querySelector("button.send"));
    expect(sends(hub)).toHaveLength(4);
    expect(youOf(pane())).toEqual([`${T.you}first`, `${T.you}first`, `${T.you}second`]);
  });

  test("if restarting for resend fails, the typed draft stays in the box and sending while starting works again on retry", async () => {
    const { hub, pane, boxOf } = await shell([]);
    await hub.resolve("chat_check_account");
    await send(boxOf(), "first");
    await hub.reject("chat_send", "made-1", "timeout");
    await click(pane()!.querySelector(".act"));
    await hub.reject("chat_send", "made-1", "closed");

    await type(boxOf(), "draft");
    await hub.reject("chat_open", "made-1", "not_installed");
    expect(boxOf().value).toBe("draft");
    expect(pane()!.querySelectorAll(".wait")).toHaveLength(0);
    expect(hub.count("chat_send")).toBe(2);

    // Try again starts normally (`resendAfterStart` is cleared): now `draft` can wait while starting.
    await click(pane()!.querySelector("[role=alert] button"));
    await key(boxOf(), { key: "Enter" });
    expect(boxOf().value).toBe("");
    expect(pane()!.querySelectorAll(".wait")).toHaveLength(1);
    await hub.resolve("chat_open", "made-1");
    expect(sends(hub)).toHaveLength(3);
    expect(youOf(pane())).toEqual([`${T.you}first`, `${T.you}draft`]);
  });

  test("a message sent while Codex initially starts that times out and resends after close still sends once without duplicate waiting turns", async () => {
    const { hub, pane, boxOf } = await starting();
    await send(boxOf(), "initial");
    await hub.resolve("chat_new");
    await hub.resolve("chat_check_account");
    expect(sends(hub)).toEqual([{ text: "initial", chat: "made-1" }]);

    await hub.reject("chat_send", "made-1", "timeout");
    await click(pane()!.querySelector(".act"));
    await hub.reject("chat_send", "made-1", "closed");
    await type(boxOf(), "next");
    await key(boxOf(), { key: "Enter" });
    expect(boxOf().value).toBe("next");
    expect(pane()!.querySelectorAll(".wait")).toHaveLength(0);

    await hub.resolve("chat_open", "made-1");
    expect(sends(hub)).toHaveLength(3);
    expect(youOf(pane())).toEqual([`${T.you}initial`, `${T.you}initial`]);
    expect(pane()!.querySelectorAll(".wait")).toHaveLength(1);
    expect(boxOf().value).toBe("next");
  });
});
