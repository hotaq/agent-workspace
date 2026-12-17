// S22: the settings file. A saved "list closed" starts the wide window closed (no open paint first); closing/opening
// the list writes it; the narrow drawer never does; a failed read or write changes nothing. A fake Tauri, never Rust.
import { describe, expect, test, vi } from "vitest";
import { SETTINGS_DEFAULT, loadSettings } from "./settings.ts";
import { MAX_PANES } from "./Chats.tsx";
import { click, dom, fakeHub, key, mountShell, resizeTo, setNarrow, useHarness } from "../lib/test/chat-harness.tsx";

useHarness();

async function screen(sidebarOpen?: boolean) {
  const hub = fakeHub();
  const host = await mountShell(hub, MAX_PANES, false, sidebarOpen === undefined ? undefined : { sidebarOpen });
  await hub.resolve("chat_list", undefined, { chats: [], next: null });
  return { hub, host, ...dom(host) };
}
const writes = (hub: ReturnType<typeof fakeHub>) => hub.calls.filter(([c]) => c === "settings_set").map(([, a]) => a);

describe("loadSettings", () => {
  test("a saved false is kept; anything else is the default (open)", async () => {
    expect(await loadSettings(async () => ({ sidebarOpen: false }))).toEqual({ sidebarOpen: false });
    for (const got of [{ sidebarOpen: true }, { sidebarOpen: "no" }, { sidebarOpen: 0 }, {}, null, undefined, 7]) {
      expect(await loadSettings(async () => got)).toEqual(SETTINGS_DEFAULT);
    }
  });
  test("a rejected, throwing or slow read gives the default", async () => {
    expect(await loadSettings(() => Promise.reject({ kind: "settings_unavailable" }))).toEqual(SETTINGS_DEFAULT);
    expect(await loadSettings(() => { throw new Error("no command"); })).toEqual(SETTINGS_DEFAULT);
    const slow = loadSettings(() => new Promise(() => {}), 400);
    await vi.advanceTimersByTimeAsync(400);
    expect(await slow).toEqual(SETTINGS_DEFAULT);
  });
});

describe("the list at 1200 px", () => {
  test("a saved closed list starts closed: the list is never drawn", async () => {
    const { $ } = await screen(false);
    expect($("nav")).toBeNull();
    expect($("header .list-toggle")).not.toBeNull();
  });
  test("with nothing saved the list starts open", async () => {
    expect((await screen()).$("nav")).not.toBeNull();
  });
  test("◫ writes closed, the list button writes open, ⌘\\ writes both ways", async () => {
    const { hub, $ } = await screen();
    await click($("nav .list-hide"));
    expect(writes(hub)).toEqual([{ patch: { sidebarOpen: false } }]);
    await click($("header .list-toggle"));
    expect($("nav")).not.toBeNull();
    await key(window, { key: "\\", metaKey: true });
    await key(window, { key: "\\", metaKey: true });
    expect(writes(hub)).toEqual([false, true, false, true].map((sidebarOpen) => ({ patch: { sidebarOpen } })));
  });
  test("a failed save changes nothing on screen", async () => {
    const { hub, $ } = await screen();
    await click($("nav .list-hide"));
    await hub.reject("settings_set", undefined, "settings_unavailable");
    expect($("nav")).toBeNull();
  });
});

describe("the drawer at 420 px", () => {
  test("a saved closed list does not matter: the drawer starts closed and opening or closing it writes nothing", async () => {
    setNarrow(true);
    const { hub, $ } = await screen(false);
    expect($("nav")).toBeNull();
    await click($("header .list-toggle"));
    expect($("nav")).not.toBeNull();
    await click($("nav .list-hide"));
    expect($("nav")).toBeNull();
    expect(writes(hub)).toEqual([]);
  });
});

describe("resizing across 560 px while the app is open (Tester F1)", () => {
  test("a saved open list comes back at 1200 px after the drawer was opened and closed at 420 px", async () => {
    const { hub, $ } = await screen(true);
    await resizeTo(true);
    expect($("nav")).toBeNull();
    await click($("header .list-toggle"));
    await click($("nav .list-hide"));
    await resizeTo(false);
    expect($("nav")).not.toBeNull();
    expect(writes(hub)).toEqual([]);
  });
  test("a saved closed list stays closed at 1200 px after the drawer was opened at 420 px", async () => {
    const { hub, $ } = await screen(false);
    await resizeTo(true);
    await click($("header .list-toggle"));
    await resizeTo(false);
    expect($("nav")).toBeNull();
    expect(writes(hub)).toEqual([]);
  });
  test("a wide choice made after a resize is the one that comes back", async () => {
    const { hub, $ } = await screen(true);
    await resizeTo(true);
    await resizeTo(false);
    await click($("nav .list-hide"));
    await resizeTo(true);
    await resizeTo(false);
    expect($("nav")).toBeNull();
    expect(writes(hub)).toEqual([{ patch: { sidebarOpen: false } }]);
  });
});
