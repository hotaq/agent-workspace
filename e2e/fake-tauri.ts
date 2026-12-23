// A fake of the Tauri bridge for the real built page: no Codex, no Tauri. `@tauri-apps/api` calls
// window.__TAURI_INTERNALS__.invoke / transformCallback; every chat_* call waits until the test settles it.
import type { Page } from "@playwright/test";

type Pending = { cmd: string; args: unknown; resolve: (v: unknown) => void; reject: (e: unknown) => void };
type Fake = { pending: Pending[]; settle: (cmd: string, ok: boolean, value: unknown) => boolean; emit: (event: string, payload: unknown) => number };

function install() {
  const callbacks = new Map<number, unknown>();
  let next = 1;
  const pending: Pending[] = [];
  /** `listen` calls: the event and the callback id `@tauri-apps/api` gave its handler */
  const listeners: { event: string; handler: number }[] = [];
  const fake: Fake = {
    pending,
    emit(event, payload) {
      const to = listeners.filter((l) => l.event === event && callbacks.has(l.handler));
      for (const l of to) (callbacks.get(l.handler) as (e: unknown) => void)({ event, id: 0, payload });
      return to.length;
    },
    settle(cmd, ok, value) {
      const at = pending.findIndex((p) => p.cmd === cmd);
      if (at < 0) return false;
      const [p] = pending.splice(at, 1);
      if (ok) p.resolve(value);
      else p.reject(value);
      return true;
    },
  };
  Object.assign(window, {
    __fake: fake,
    __TAURI_INTERNALS__: {
      transformCallback(cb: unknown) {
        const id = next++;
        callbacks.set(id, cb);
        return id;
      },
      unregisterCallback(id: number) {
        callbacks.delete(id);
      },
      invoke(cmd: string, args: unknown) {
        if ((args as { archived?: boolean } | null)?.archived === true && (cmd === "chat_list" || cmd === "chat_folders")) {
          return Promise.resolve({ chats: [], next: null, partial: false });
        }
        if (cmd === "default_folder") return Promise.resolve(null); // S35: these tests give Default no folder of its own
        if (cmd === "settings_get" || cmd === "settings_set") return Promise.resolve({ sidebarOpen: true }); // S22: the settings file, nothing saved
        if (cmd === "plugin:event|listen") {
          const a = args as { event: string; handler: number };
          listeners.push({ event: a.event, handler: a.handler });
        }
        if (cmd.startsWith("plugin:event|")) return Promise.resolve(next++);
        return new Promise((resolve, reject) => pending.push({ cmd, args, resolve, reject }));
      },
    },
    __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
  });
}

export const fakeTauri = (page: Page) => page.addInitScript(install);

/** Settles the oldest waiting `cmd`; fails the test when none waits */
export async function settle(page: Page, cmd: string, ok: boolean, value: unknown = null) {
  await page.waitForFunction((c) => (window as unknown as { __fake: Fake }).__fake.pending.some((p) => p.cmd === c), cmd, { timeout: 5_000 });
  const done = await page.evaluate(([c, o, v]) => (window as unknown as { __fake: Fake }).__fake.settle(c as string, o as boolean, v), [cmd, ok, value] as const);
  if (!done) throw new Error(`no ${cmd} waiting`);
}

/** Sends a Tauri event to the page's listeners (S10: a folder chat's steps and cards); fails when none listens */
export async function emit(page: Page, event: string, payload: unknown) {
  const got = await page.evaluate(([e, p]) => (window as unknown as { __fake: Fake }).__fake.emit(e as string, p), [event, payload] as const);
  if (got === 0) throw new Error(`no listener for ${event}`);
}

/** The args of the oldest waiting `cmd` (after it is called) */
export async function argsOf(page: Page, cmd: string): Promise<unknown> {
  await page.waitForFunction((c) => (window as unknown as { __fake: Fake }).__fake.pending.some((p) => p.cmd === c), cmd, { timeout: 5_000 });
  return page.evaluate((c) => (window as unknown as { __fake: Fake }).__fake.pending.find((p) => p.cmd === c)!.args, cmd);
}

/** Saved chats' rows are in the open chat's Chats panel (S33): opens it when it is shut */
export async function openChats(page: Page) {
  const pane = page.locator("section.pane:not([hidden])");
  if ((await pane.locator(".chats-of").count()) === 0) await pane.locator(".bot-chats-btn").click();
}
