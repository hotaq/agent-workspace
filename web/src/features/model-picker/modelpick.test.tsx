// S14: the model and thinking picker: the rules of modelpick.ts and the picker in the chat's text box (ModelPicker.tsx,
// Thinking.tsx, ChatPane.tsx), with a fake Tauri for Rust; never Codex. Sample model names only.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { ChatPane } from "../../app/ChatPane.tsx";
import { type Api } from "../chat/chat.ts";
import { T } from "../../copy/strings.ts";
import { type Model, RETRY_MS, effortFor, effortWord, pickView, readModels, readPick, resetModelList, shownPick, startEffort, useModelPick } from "./modelpick.ts";
import { FOLDER_RESTARTED } from "../folder/folder.ts";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const ALPHA = { id: "fake-alpha", name: "Alpha", description: "Fast and light", defaultEffort: "medium", isDefault: true, efforts: [{ effort: "low", description: "Quick" }, { effort: "medium", description: null }, { effort: "high", description: null }] };
const BETA = { id: "fake-beta", name: "Beta with a very long display name that goes on and on", description: null, defaultEffort: "low", isDefault: false, efforts: [{ effort: "minimal", description: null }, { effort: "low", description: null }] };
const PLAIN = { id: "fake-plain", name: "Plain", description: "No thinking to choose", defaultEffort: null, isDefault: false, efforts: [] };
const MODELS: Model[] = [ALPHA, BETA, PLAIN];

describe("the rules (modelpick.ts)", () => {
  test("what Rust sends is read as it is; a model with no plain id, or twice, is left out; no name: its id; long words are cut", () => {
    expect(readModels([ALPHA, { id: "", name: "x" }, { name: "no id" }, null, "x", { ...ALPHA, name: "again" }, { id: "m", efforts: [{ effort: "low" }, { effort: "low" }, { effort: "" }, 5] }])).toEqual([
      ALPHA,
      { id: "m", name: "m", description: null, defaultEffort: null, isDefault: false, efforts: [{ effort: "low", description: null }] },
    ]);
    expect(readModels(undefined)).toEqual([]);
    expect(readModels({ models: [] })).toEqual([]);
    expect(readModels([{ id: "m", name: "n".repeat(500), description: "d".repeat(900) }])[0]).toMatchObject({ name: "n".repeat(100), description: "d".repeat(300) });
    expect([readPick({ model: "a", effort: "high" }), readPick({ model: "a", effort: null }), readPick({ model: "a" }), readPick({ effort: "x" }), readPick(null)]).toEqual([{ model: "a", effort: "high" }, { model: "a", effort: null }, { model: "a", effort: null }, null, null]);
  });

  test("a model starts at its default effort, else its first, else none; a pick keeps the effort when the model has it", () => {
    expect([startEffort(ALPHA), startEffort({ ...ALPHA, defaultEffort: "gone" }), startEffort({ ...ALPHA, defaultEffort: null }), startEffort(PLAIN)]).toEqual(["medium", "low", "low", null]);
    expect([effortFor(ALPHA, "high"), effortFor(BETA, "high"), effortFor(BETA, null), effortFor(PLAIN, "high")]).toEqual(["high", "low", "low", null]);
    expect(["low", "medium", "high", "xhigh", "max", "minimal", "none", ""].map(effortWord)).toEqual(["Low", "Medium", "High", "Extra high", "Max", "Minimal", "None", ""]); // S23: one map for Codex and Claude; an unknown level is capitalised
  });

  test("with a list: the saved pick; else what the thread uses (if the list knows it); else the list's default; a saved pair the list lost never shows", () => {
    const shown = (saved: Parameters<typeof shownPick>[1], inUse: Parameters<typeof shownPick>[2], list = MODELS) => {
      const s = shownPick(list, saved, inUse);
      return s && [s.model.id, s.effort];
    };
    expect(shown({ model: "fake-beta", effort: "minimal" }, { model: "fake-alpha", effort: "high" })).toEqual(["fake-beta", "minimal"]);
    expect(shown(null, { model: "fake-alpha", effort: "high" })).toEqual(["fake-alpha", "high"]);
    expect(shown(null, { model: "fake-beta", effort: "weird" })).toEqual(["fake-beta", "low"]);
    expect(shown(null, null)).toEqual(["fake-alpha", "medium"]);
    expect(shown({ model: "gone", effort: "high" }, null)).toEqual(["fake-alpha", "medium"]);
    expect(shown({ model: "fake-alpha", effort: "ultra" }, null)).toEqual(["fake-alpha", "medium"]);
    expect(shown({ model: "fake-plain", effort: "high" }, null)).toEqual(["fake-alpha", "medium"]);
    expect(shown({ model: "fake-alpha", effort: null }, null)).toEqual(["fake-alpha", "medium"]);
    expect(shown(null, null, [BETA, PLAIN])).toEqual(["fake-beta", "low"]); // no default in the list: its first model
    expect(shown({ model: "fake-plain", effort: null }, null)).toEqual(["fake-plain", null]);
    expect(shown(null, null, [])).toBeNull();
  });

  test("without a list: only what is in use, locked; an unsent pick is never shown; nothing in use: no picker", () => {
    const saved = { model: "fake-beta", effort: "low" };
    const use = { model: "fake-alpha", effort: "high" };
    expect(pickView(null, saved, use)).toEqual({ kind: "locked", name: "fake-alpha", effort: "high", loading: true });
    expect(pickView("failed", saved, use)).toEqual({ kind: "locked", name: "fake-alpha", effort: "high", loading: false });
    expect(pickView("failed", saved, null)).toBeNull();
    expect(pickView(null, saved, null)).toBeNull();
    expect(pickView(MODELS, saved, use)).toMatchObject({ kind: "live", effort: "low", model: BETA });
    expect(pickView([], saved, use)).toEqual({ kind: "locked", name: "fake-alpha", effort: "high", loading: false });
  });
});

// ---- the picker in the chat ----

type Pending = { cmd: string; args?: Record<string, unknown>; resolve: (v: unknown) => void; reject: (e: unknown) => void };

function fake() {
  const calls: [string, Record<string, unknown> | undefined][] = [];
  const pending: Pending[] = [];
  const handlers = new Map<string, ((e: { payload: unknown }) => void)[]>();
  let turns = 0;
  const api: Api = {
    invoke: <T,>(cmd: string, args?: Record<string, unknown>) => {
      calls.push([cmd, args]);
      if (cmd === "chat_send") turns++;
      return new Promise<T>((resolve, reject) => pending.push({ cmd, args, resolve: resolve as (v: unknown) => void, reject }));
    },
    listen: async (event, handler) => {
      const list = handlers.get(event) ?? [];
      list.push(handler as (e: { payload: unknown }) => void);
      handlers.set(event, list);
      return () => handlers.set(event, (handlers.get(event) ?? []).filter((h) => h !== handler));
    },
  };
  const take = (cmd: string) => {
    const at = pending.findIndex((p) => p.cmd === cmd);
    if (at < 0) throw new Error(`no pending ${cmd}`);
    return pending.splice(at, 1)[0];
  };
  return {
    api,
    calls,
    emit: async (event: string, payload: unknown) => act(async () => (handlers.get(event) ?? []).forEach((h) => h({ payload }))),
    has: (cmd: string) => pending.some((p) => p.cmd === cmd),
    count: (cmd: string) => calls.filter(([c]) => c === cmd).length,
    lastArgs: (cmd: string) => calls.filter(([c]) => c === cmd).at(-1)?.[1],
    resolve: async (cmd: string, value: unknown = null) => {
      const p = take(cmd);
      if (cmd === "chat_send") value = { turn: turns, text: String(value ?? "answer"), parts: [String(value ?? "answer")] };
      await act(async () => p.resolve(value));
    },
    /** Every waiting `cmd` gets the same answer, oldest first (the chat's values are asked again when the list comes) */
    resolveAll: async (cmd: string, value: unknown) => {
      while (pending.some((p) => p.cmd === cmd)) await act(async () => take(cmd).resolve(value));
    },
    reject: async (cmd: string, kind: string) => {
      const p = take(cmd);
      await act(async () => p.reject({ kind, message: "SECRET" }));
    },
  };
}

let root: Root;
let host: HTMLDivElement;
let tauri: ReturnType<typeof fake>;
const $ = <E extends Element = HTMLElement>(sel: string) => host.querySelector<E>(sel);
const $$ = (sel: string) => [...host.querySelectorAll<HTMLElement>(sel)];
const picker = () => $<HTMLButtonElement>("button.pick-in");
const menu = () => $(".pick-menu");
const rows = () => $$(".pick-menu [role=menuitemradio]");
const slider = () => $("[role=slider]");
const box = () => $<HTMLTextAreaElement>("textarea")!;
const label = () => picker()!.textContent;

async function mount(active = true) {
  tauri = fake();
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  await act(async () => root.render(<ChatPane api={tauri.api} active={active} />));
}
async function again(active: boolean) {
  await act(async () => root.render(<ChatPane api={tauri.api} active={active} />));
}
/** A chat that started, with Rust's answers to the list and to the chat's own values */
async function chat(list: unknown = MODELS, own: unknown = { pick: null, inUse: null }) {
  await mount();
  await tauri.resolve("chat_start", { chat: "c", loaded: false, turns: [], lastTurn: 0 });
  if (list === "fail") await tauri.reject("models_list", "timeout");
  else if (list !== "wait") await tauri.resolve("models_list", { models: list });
  await tauri.resolveAll("chat_model", own);
}
async function key(target: EventTarget, k: string, init: KeyboardEventInit = {}) {
  const e = new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true, ...init });
  await act(async () => target.dispatchEvent(e));
  return e;
}
async function click(el: Element | null | undefined) {
  expect(el).toBeTruthy();
  await act(async () => (el as HTMLElement).click());
}
async function type(value: string) {
  const set = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!;
  await act(async () => {
    set.call(box(), value);
    box().dispatchEvent(new Event("input", { bubbles: true }));
  });
}
const setCall = () => tauri.lastArgs("chat_model_set");

beforeEach(() => {
  resetModelList(); // the list is the window's: nothing of an earlier test is left
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval", "Date"] });
});
afterEach(async () => {
  await act(async () => root?.unmount());
  host?.remove();
  vi.useRealTimers();
});

describe("the picker button", () => {
  test("it asks the list and the chat's values once the chat is ready, and there is no picker until Rust says what is in use or gives a list", async () => {
    await mount();
    expect(tauri.count("models_list") + tauri.count("chat_model")).toBe(0); // the chat is still starting
    await tauri.resolve("chat_start", { chat: "c", loaded: false, turns: [], lastTurn: 0 });
    expect([tauri.count("models_list"), tauri.count("chat_model")]).toEqual([1, 1]);
    expect(picker()).toBeNull();
    await tauri.resolve("models_list", { models: MODELS });
    expect(picker()).toBeNull(); // the list is here, but the chat has not said what it has: no default shown yet
    await tauri.resolveAll("chat_model", { pick: null, inUse: null });
    expect(label()).toBe("Alpha" + "Medium"); // no pick, nothing in use: the list's default
  });

  test("until the chat has said what it has there is no picker, so a default is never taken for its pick; a reply of nothing, or an error, ends the wait", async () => {
    await mount();
    await tauri.resolve("chat_start", { chat: "c", loaded: false, turns: [], lastTurn: 0 });
    await tauri.resolve("models_list", { models: MODELS });
    expect(picker()).toBeNull();
    expect(tauri.has("chat_model")).toBe(true);
    await tauri.resolveAll("chat_model", { pick: { model: "fake-beta", effort: "low" }, inUse: null });
    expect(label()).toBe(`${BETA.name}Low`); // the chat's own, never "Alpha" first
    await act(async () => root.unmount());
    host.remove();
    await mount();
    await tauri.resolve("chat_start", { chat: "c", loaded: false, turns: [], lastTurn: 0 });
    await tauri.resolve("models_list", { models: MODELS });
    while (tauri.has("chat_model")) await tauri.reject("chat_model", "not_open");
    expect(label()).toBe("AlphaMedium"); // the chat is not open: it has nothing to say, so the list's default
  });

  test("it is a button before the ring and the buttons, after the text: text · picker · Send; the full words are its title and aria-label", async () => {
    await chat(MODELS, { pick: { model: "fake-alpha", effort: "high" }, inUse: { model: "fake-alpha", effort: "medium" } });
    const b = picker()!;
    expect([...b.parentElement!.children].map((c) => c.tagName + (c.className ? "." + c.className.split(" ")[0] : ""))).toEqual(["LABEL.sr", "TEXTAREA", "BUTTON.pick-in", "BUTTON.btn"]);
    expect(b.querySelector(".pm")!.textContent + "|" + b.querySelector(".pe")!.textContent).toBe("Alpha|High");
    const full = T.model.button("Alpha", "High");
    expect(full).toBe("Model: Alpha, thinking: High. Change model");
    expect([b.title, b.getAttribute("aria-label"), b.getAttribute("aria-haspopup"), b.getAttribute("aria-expanded"), b.hasAttribute("data-solo")]).toEqual([full, full, "menu", "false", false]);
    expect(b.querySelector("svg.chev")).not.toBeNull();
  });

  test("the pick is shown, not what the thread uses; a model with no efforts shows its name only", async () => {
    await chat(MODELS, { pick: { model: "fake-plain", effort: null }, inUse: { model: "fake-alpha", effort: "high" } });
    expect([label(), picker()!.hasAttribute("data-solo"), picker()!.getAttribute("aria-label")]).toEqual(["Plain", true, "Model: Plain. Change model"]);
  });
});

describe("the menu", () => {
  test("it opens upward with the models, each with its own description, and the Thinking row; focus is on the chosen model", async () => {
    await chat(MODELS, { pick: { model: "fake-alpha", effort: "high" }, inUse: null });
    expect(menu()).toBeNull();
    await click(picker());
    expect(picker()!.getAttribute("aria-expanded")).toBe("true");
    const m = menu()!;
    expect([m.getAttribute("role"), m.getAttribute("aria-label"), m.classList.contains("wide")]).toEqual(["menu", T.model.menu, true]);
    expect(m.querySelector(".menu-label")!.textContent).toBe(T.model.label);
    expect(picker()!.nextElementSibling).toBe(m); // it belongs to the box, right after the button
    expect(rows().map((r) => [r.querySelector(".txt")!.firstChild!.textContent, r.querySelector("small")?.textContent ?? null, r.getAttribute("aria-checked"), r.tabIndex])).toEqual([
      ["Alpha", "Fast and light", "true", -1],
      [BETA.name, null, "false", -1], // Codex gave no description: none is made up
      ["Plain", "No thinking to choose", "false", -1],
    ]);
    expect(rows()[0].querySelector(".ck")).not.toBeNull();
    expect(rows()[1].querySelector(".ck")).toBeNull();
    expect(document.activeElement).toBe(rows()[0]);
    expect(m.querySelector(".gate-head")!.textContent).toBe(`${T.model.thinking}High`);
    expect([slider()!.getAttribute("aria-valuenow"), slider()!.getAttribute("aria-valuemax"), slider()!.getAttribute("aria-valuetext")]).toEqual(["2", "2", "High"]);
    await click(picker());
    expect(menu()).toBeNull();
  });

  test("a model that has no efforts has no Thinking row, no line and no slider; one effort shows the word only", async () => {
    await chat(MODELS, { pick: { model: "fake-plain", effort: null }, inUse: null });
    await click(picker());
    expect([$(".gate-head"), slider(), $(".pick-menu hr")]).toEqual([null, null, null]);
    await act(async () => root.unmount());
    host.remove();
    await chat([{ ...ALPHA, efforts: [ALPHA.efforts[1]] }], { pick: null, inUse: null });
    await click(picker());
    expect([$(".gate-head")!.textContent, slider()]).toEqual([`${T.model.thinking}Medium`, null]);
  });

  test("picking a model checks it at once and keeps the menu open, with focus on the slider; its effort is kept if it has it, else its own start", async () => {
    await chat(MODELS, { pick: { model: "fake-alpha", effort: "low" }, inUse: null });
    await click(picker());
    await click(rows()[1]); // Beta has no "low"? it has: minimal, low
    expect(setCall()).toEqual({ model: "fake-beta", effort: "low" });
    expect(label()).toBe(`${BETA.name}Low`);
    expect(menu()).not.toBeNull();
    expect(document.activeElement).toBe(slider());
    expect(rows().map((r) => r.getAttribute("aria-checked"))).toEqual(["false", "true", "false"]);
    expect(slider()!.getAttribute("aria-valuemax")).toBe("1"); // only Beta's efforts
    await tauri.resolve("chat_model_set", { model: "fake-beta", effort: "low" });
    await click(rows()[0]);
    expect(setCall()).toEqual({ model: "fake-alpha", effort: "low" });
    // an effort the new model doesn't have: its default (Alpha's is medium)
    await tauri.resolve("chat_model_set", { model: "fake-alpha", effort: "low" });
    await click(rows()[1]);
    await key(slider()!, "ArrowLeft");
    expect(setCall()).toEqual({ model: "fake-beta", effort: "minimal" });
    await click(rows()[0]);
    expect(setCall()).toEqual({ model: "fake-alpha", effort: "medium" }); // minimal is not Alpha's: its own start
    await click(rows()[2]);
    expect(setCall()).toEqual({ model: "fake-plain", effort: null });
    expect(slider()).toBeNull();
    expect(document.activeElement).toBe(rows()[2]); // nothing to step: focus stays on the row
  });

  test("the screen shows the pick at once; Rust's answer confirms it, and an older answer never undoes a newer pick", async () => {
    await chat(MODELS, { pick: { model: "fake-alpha", effort: "low" }, inUse: null });
    await click(picker());
    await click(rows()[1]); // Beta, low
    await key(slider()!, "ArrowLeft"); // Beta, minimal
    expect(label()).toBe(`${BETA.name}Minimal`);
    await tauri.resolve("chat_model_set", { model: "fake-beta", effort: "low" }); // the older answer
    expect(label()).toBe(`${BETA.name}Minimal`);
    await tauri.resolve("chat_model_set", { model: "fake-beta", effort: "minimal" });
    expect(label()).toBe(`${BETA.name}Minimal`);
    expect(slider()!.getAttribute("aria-valuetext")).toBe("Minimal");
  });

  test("the slider steps with the arrow keys and each step is a pick; Enter closes the menu and the text box takes focus", async () => {
    await chat(MODELS, { pick: { model: "fake-alpha", effort: "medium" }, inUse: null });
    await click(picker());
    slider()!.focus();
    await key(slider()!, "ArrowRight");
    expect([setCall(), label(), menu() !== null]).toEqual([{ model: "fake-alpha", effort: "high" }, "AlphaHigh", true]);
    expect(slider()!.getAttribute("aria-valuetext")).toBe("High");
    expect($(".gate-v")!.textContent).toBe("High");
    await key(slider()!, "Home");
    expect(setCall()).toEqual({ model: "fake-alpha", effort: "low" });
    await key(slider()!, "ArrowDown"); // already the lowest
    expect(tauri.count("chat_model_set")).toBe(2);
    const enter = await key(slider()!, "Enter");
    expect([enter.defaultPrevented, menu(), document.activeElement]).toEqual([true, null, box()]);
  });

  test("letting go of a press on the slider picks the effort once: the menu stays open and the slider keeps focus (owner, 2026-12-09)", async () => {
    await chat(MODELS, { pick: { model: "fake-alpha", effort: "medium" }, inUse: null });
    await click(picker());
    const s = slider()!;
    vi.spyOn(s, "getBoundingClientRect").mockReturnValue({ left: 0, width: 222, top: 0, right: 222, bottom: 32, height: 32, x: 0, y: 0, toJSON() {} });
    s.setPointerCapture = () => {};
    const ev = async (type: string, x: number) => {
      const e = new MouseEvent(type, { bubbles: true, cancelable: true, clientX: x });
      Object.assign(e, { pointerId: 1 });
      await act(async () => s.dispatchEvent(e));
    };
    await ev("pointerdown", 11 + 100); // the middle: already "medium"
    await ev("pointermove", 11 + 200); // the last stop of three: "high"
    await ev("pointerup", 0);
    expect([tauri.count("chat_model_set"), setCall(), menu() !== null, document.activeElement === slider()]).toEqual([1, { model: "fake-alpha", effort: "high" }, true, true]);
  });

  test("an arrow on the slider doesn't move between models; arrows, Home and End on a model row do, around the ends", async () => {
    await chat();
    await click(picker());
    expect(document.activeElement).toBe(rows()[0]); // the default
    await key(rows()[0], "ArrowDown");
    expect(document.activeElement).toBe(rows()[1]);
    await key(rows()[1], "ArrowUp");
    await key(rows()[0], "ArrowUp");
    expect(document.activeElement).toBe(rows()[2]);
    await key(rows()[2], "Home");
    expect(document.activeElement).toBe(rows()[0]);
    await key(rows()[0], "End");
    expect(document.activeElement).toBe(rows()[2]);
    slider()?.focus(); // (Plain has none) back to a model with a slider
    await key(rows()[2], "Home");
    await click(rows()[0]);
    expect(document.activeElement).toBe(slider());
    await key(slider()!, "ArrowUp");
    expect(rows().map((r) => r.getAttribute("aria-checked"))).toEqual(["true", "false", "false"]);
    expect(document.activeElement).toBe(slider());
  });

  test("the picker opens with ArrowUp or ArrowDown; Enter and Space are its click", async () => {
    await chat();
    picker()!.focus();
    const up = await key(picker()!, "ArrowUp");
    expect([up.defaultPrevented, menu() !== null]).toEqual([true, true]);
    await key(menu()!, "Escape");
    expect(menu()).toBeNull();
    await key(picker()!, "ArrowDown");
    expect(menu()).not.toBeNull();
  });

  test("Esc closes the menu only: focus goes back to the picker and a running turn is not stopped (S10's rule)", async () => {
    await chat();
    await type("work");
    await key(box(), "Enter");
    expect($(".btn.stop")).not.toBeNull(); // working
    await click(picker());
    expect(picker()!.disabled).toBe(false); // never disabled by the phase
    const esc = await key(rows()[0], "Escape");
    expect([esc.defaultPrevented, menu(), document.activeElement, tauri.count("chat_stop")]).toEqual([true, null, picker(), 0]);
    await click(picker());
    slider()!.focus();
    await key(slider()!, "Escape");
    expect([menu(), document.activeElement, tauri.count("chat_stop")]).toEqual([null, picker(), 0]);
    await key(box(), "Escape"); // the box's own Esc still stops
    expect(tauri.count("chat_stop")).toBe(1);
  });

  test("Tab and a click outside close the menu without choosing", async () => {
    await chat();
    await click(picker());
    await key(rows()[0], "Tab", { shiftKey: true });
    expect([menu(), tauri.count("chat_model_set")]).toEqual([null, 0]);
    await click(picker());
    await act(async () => document.body.dispatchEvent(new Event("pointerdown", { bubbles: true })));
    expect([menu(), tauri.count("chat_model_set")]).toEqual([null, 0]);
    await click(picker());
    await act(async () => menu()!.dispatchEvent(new Event("pointerdown", { bubbles: true })));
    expect(menu()).not.toBeNull(); // inside is not outside
  });

  test("a pick while Codex works is allowed and goes to Rust; what the thread uses is asked again only when the turn ends", async () => {
    await chat(MODELS, { pick: null, inUse: { model: "fake-alpha", effort: "medium" } });
    expect(tauri.count("chat_model")).toBe(2); // when ready, and when the list came
    await type("go");
    await key(box(), "Enter");
    await click(picker());
    await click(rows()[1]);
    expect(setCall()).toEqual({ model: "fake-beta", effort: "low" });
    expect(tauri.count("chat_model")).toBe(2); // not during the turn
    expect(tauri.lastArgs("chat_send")).toEqual({ text: "go" }); // the pick is Rust's to send, with the next message
    await tauri.resolve("chat_send", "done");
    expect(tauri.count("chat_model")).toBe(3);
  });
});

describe("no list, or a list that failed", () => {
  test("only what the thread uses shows, locked: it can't be opened, and an unsent pick is not shown as in use", async () => {
    await chat("fail", { pick: { model: "fake-beta", effort: "low" }, inUse: { model: "fake-alpha", effort: "high" } });
    const b = picker()!;
    const text = T.model.keeps("fake-alpha", "High");
    expect(text).toBe("Model: fake-alpha, thinking: High. Couldn’t load the models, so this chat keeps them.");
    expect([b.textContent, b.getAttribute("aria-disabled"), b.title, b.getAttribute("aria-label"), b.hasAttribute("aria-haspopup"), b.hasAttribute("aria-expanded"), b.querySelector(".chev")]).toEqual(["fake-alphaHigh", "true", text, text, false, false, null]);
    await click(b);
    await key(b, "ArrowUp");
    await key(b, "ArrowDown");
    expect(menu()).toBeNull();
    expect(tauri.count("chat_model_set")).toBe(0);
  });

  test("before the list has answered it says it is loading; when the list comes the picker turns live in place", async () => {
    await chat("wait", { pick: null, inUse: { model: "fake-alpha", effort: "high" } });
    expect([label(), picker()!.title, picker()!.getAttribute("aria-disabled")]).toEqual(["fake-alphaHigh", T.model.loading("fake-alpha", "High"), "true"]);
    const same = picker();
    await tauri.resolve("models_list", { models: MODELS });
    await tauri.resolveAll("chat_model", { pick: null, inUse: { model: "fake-alpha", effort: "high" } });
    expect([label(), picker()!.hasAttribute("aria-disabled"), picker()!.getAttribute("aria-haspopup")]).toEqual(["AlphaHigh", false, "menu"]);
    expect(picker()).toBe(same);
  });

  test("a model with no efforts in use shows its id alone; nothing in use: no picker and the box is as before", async () => {
    await chat("fail", { pick: null, inUse: { model: "fake-plain", effort: null } });
    expect([label(), picker()!.title]).toEqual(["fake-plain", T.model.keeps("fake-plain", null)]);
    await act(async () => root.unmount());
    host.remove();
    await chat("fail", { pick: { model: "fake-beta", effort: "low" }, inUse: null });
    expect(picker()).toBeNull();
    expect($$(".box > *").map((e) => e.tagName)).toEqual(["LABEL", "TEXTAREA", "BUTTON"]);
  });

  test("a list with no models is a failed list", async () => {
    await chat([], { pick: null, inUse: { model: "fake-alpha", effort: "high" } });
    expect([label(), picker()!.getAttribute("aria-disabled")]).toEqual(["fake-alphaHigh", "true"]);
  });

  test("it asks again when the chat gets focus after a minute, and not sooner; once there is a list it doesn't", async () => {
    await chat("fail", { pick: null, inUse: { model: "fake-alpha", effort: "high" } });
    expect(tauri.count("models_list")).toBe(1);
    await again(false);
    await again(true);
    expect(tauri.count("models_list")).toBe(1);
    await again(false);
    await act(async () => vi.setSystemTime(Date.now() + RETRY_MS));
    await again(true);
    expect(tauri.count("models_list")).toBe(2);
    await tauri.resolve("models_list", { models: MODELS });
    expect(picker()!.getAttribute("aria-disabled")).toBe("true"); // the list is back, the chat's values are not yet
    await tauri.resolveAll("chat_model", { pick: null, inUse: { model: "fake-alpha", effort: "high" } });
    expect(picker()!.getAttribute("aria-disabled")).toBeNull();
    await again(false);
    await act(async () => vi.setSystemTime(Date.now() + 10 * RETRY_MS));
    await again(true);
    expect(tauri.count("models_list")).toBe(2);
  });

  test("a model Rust refuses (the list changed): the list and the chat's values are asked again", async () => {
    await chat();
    await click(picker());
    await click(rows()[1]);
    await tauri.reject("chat_model_set", "bad_model");
    expect([tauri.count("models_list"), tauri.count("chat_model")]).toEqual([2, 3]);
    await tauri.resolve("models_list", { models: [ALPHA] });
    await tauri.resolveAll("chat_model", { pick: { model: "fake-alpha", effort: "medium" }, inUse: null });
    expect(rows().map((r) => r.querySelector(".txt")!.firstChild!.textContent)).toEqual(["Alpha"]);
    expect(label()).toBe("AlphaMedium");
  });

  test("an older answer of the chat's values doesn't undo a pick made since; a reply after the chat is gone does nothing", async () => {
    await chat(MODELS, { pick: { model: "fake-alpha", effort: "high" }, inUse: null });
    await type("go");
    await key(box(), "Enter");
    await tauri.resolve("chat_send", "done"); // asks the chat's values again: left pending
    expect(tauri.has("chat_model")).toBe(true);
    await click(picker());
    await click(rows()[1]);
    expect(label()).toBe(`${BETA.name}Low`);
    await tauri.resolve("chat_model", { pick: { model: "fake-alpha", effort: "high" }, inUse: { model: "fake-alpha", effort: "high" } });
    expect(label()).toBe(`${BETA.name}Low`);
    await act(async () => root.unmount());
    await tauri.resolve("chat_model_set", { model: "fake-beta", effort: "low" }); // no error after unmount
  });
});

describe("round 2 (Tester, #107)", () => {
  test("Tab on a model row goes on to the slider and the menu stays open; Tab on the slider, Shift+Tab on a row, and Tab on a model with no slider leave the menu", async () => {
    await chat(MODELS, { pick: { model: "fake-alpha", effort: "medium" }, inUse: null });
    await click(picker());
    await key(rows()[0], "Tab");
    expect(menu()).not.toBeNull();
    await key(slider()!, "Tab");
    expect(menu()).toBeNull();
    await click(picker());
    await key(rows()[0], "Tab", { shiftKey: true });
    expect(menu()).toBeNull();
    await click(picker());
    await click(rows()[2]); // Plain: no slider
    await key(rows()[2], "Tab");
    expect(menu()).toBeNull();
  });

  test("one list for the window: a chat whose ask failed takes the list from the other chat, which then shows only what its thread uses", async () => {
    await chat(MODELS, { pick: { model: "fake-beta", effort: "low" }, inUse: { model: "fake-alpha", effort: "high" } });
    expect(label()).toBe(`${BETA.name}Low`);
    const first = tauri;
    const other = document.createElement("div");
    document.body.append(other);
    const root2 = createRoot(other);
    const second = fake();
    await act(async () => root2.render(<ChatPane api={second.api} active={false} />));
    await second.resolve("chat_start", { chat: "d", loaded: false, turns: [], lastTurn: 0 });
    await second.reject("models_list", "timeout"); // the second chat's ask fails: Rust has no list now
    expect(first.count("models_list")).toBe(1);
    await first.resolveAll("chat_model", { pick: { model: "fake-beta", effort: "low" }, inUse: { model: "fake-alpha", effort: "high" } });
    expect([label(), picker()!.getAttribute("aria-disabled")]).toEqual(["fake-alphaHigh", "true"]); // not the unsent Beta, not the old list
    await act(async () => root2.unmount());
    other.remove();
  });

  test("Codex started again in a folder chat: a failed list is asked again; a list that came is not", async () => {
    await chat("fail", { pick: null, inUse: { model: "fake-alpha", effort: "high" } });
    expect(tauri.count("models_list")).toBe(1);
    await tauri.emit(FOLDER_RESTARTED, { chat: "c" });
    expect(tauri.count("models_list")).toBe(2);
    await tauri.resolve("models_list", { models: MODELS });
    await tauri.emit(FOLDER_RESTARTED, { chat: "c" });
    expect(tauri.count("models_list")).toBe(2);
  });

  test("another folder is another chat: what the old one had is forgotten and the new one's values are asked", async () => {
    const api = fake();
    function Probe({ folder }: { folder: string | null }) {
      const { view } = useModelPick(api.api, true, false, true, folder);
      return <p id="v">{view === null ? "none" : view.kind === "live" ? `${view.model.id}/${view.effort}` : `locked ${view.name}`}</p>;
    }
    host = document.createElement("div");
    document.body.append(host);
    root = createRoot(host);
    tauri = api;
    await act(async () => root.render(<Probe folder="/a" />));
    await api.resolve("models_list", { models: MODELS });
    await api.resolveAll("chat_model", { pick: { model: "fake-beta", effort: "low" }, inUse: null });
    expect($("#v")!.textContent).toBe("fake-beta/low");
    await act(async () => root.render(<Probe folder="/b" />));
    expect($("#v")!.textContent).toBe("none"); // not the old chat's pick while the new one answers
    expect(api.has("chat_model")).toBe(true);
    await api.resolveAll("chat_model", { pick: null, inUse: null });
    expect($("#v")!.textContent).toBe("fake-alpha/medium");
  });

  test("a list that comes back stays locked on what the thread uses until the chat's own values answer again: the label is what the next message sends (Tester, #107 round 2)", async () => {
    await chat(MODELS, { pick: { model: "fake-beta", effort: "low" }, inUse: { model: "fake-alpha", effort: "high" } });
    expect(label()).toBe(`${BETA.name}Low`);
    const other = document.createElement("div");
    document.body.append(other);
    const root2 = createRoot(other);
    const second = fake();
    await act(async () => root2.render(<ChatPane api={second.api} active={false} />));
    await second.resolve("chat_start", { chat: "d", loaded: false, turns: [], lastTurn: 0 });
    await second.reject("models_list", "timeout"); // the list fails: Rust forgets the pick of this chat
    await tauri.resolveAll("chat_model", { pick: null, inUse: { model: "fake-alpha", effort: "high" } });
    expect([label(), picker()!.getAttribute("aria-disabled")]).toEqual(["fake-alphaHigh", "true"]);
    await act(async () => vi.setSystemTime(Date.now() + RETRY_MS));
    await again(false);
    await again(true); // this chat gets focus: the list is asked again
    await tauri.resolve("models_list", { models: MODELS }); // and comes back; this chat's values are on their way
    expect([label(), picker()!.getAttribute("aria-disabled")]).toEqual(["fake-alphaHigh", "true"]); // not "Alpha" with a live picker
    await click(picker());
    expect(menu()).toBeNull();
    await tauri.resolveAll("chat_model", { pick: { model: "fake-beta", effort: "low" }, inUse: { model: "fake-alpha", effort: "high" } });
    expect([label(), picker()!.getAttribute("aria-disabled")]).toEqual([`${BETA.name}Low`, null]);
    await act(async () => root2.unmount());
    other.remove();
  });

  test("a text chat asks for a failed list again when a turn ends (Codex may have started again under it), and not when the list is there", async () => {
    await chat("fail", { pick: null, inUse: { model: "fake-alpha", effort: "high" } });
    expect(tauri.count("models_list")).toBe(1);
    await type("go");
    await key(box(), "Enter");
    expect(tauri.count("models_list")).toBe(1); // not during the turn
    await tauri.resolve("chat_send", "done");
    expect(tauri.count("models_list")).toBe(2);
    await tauri.resolve("models_list", { models: MODELS });
    await tauri.resolveAll("chat_model", { pick: null, inUse: null });
    await type("again");
    await key(box(), "Enter");
    await tauri.resolve("chat_send", "done");
    expect(tauri.count("models_list")).toBe(2); // there is a list now
  });
});

// ---- S16: the engines in the menu (providers.ts decides; the picker draws) ----

describe("the engine groups in the menu (S16, #139)", () => {
  /** A new chat with Claude allowed and the Codex list there */
  async function withClaude() {
    host = document.createElement("div");
    document.body.append(host);
    root = createRoot(host);
    tauri = fake();
    await act(async () => root.render(<ChatPane api={tauri.api} active allowClaude />));
    await tauri.resolve("chat_start", { chat: "c", loaded: false, turns: [], lastTurn: 0 });
    await tauri.resolve("models_list", { models: MODELS });
    await tauri.resolveAll("chat_model", { pick: { model: "fake-alpha", effort: "high" }, inUse: null });
  }
  const labels = (scope: Element) => [...scope.querySelectorAll(".menu-label")].map((l) => l.textContent);

  const claudeMark = () => $('[role="tab"][data-provider="claude"]');
  test("the marks and the list scroll; Thinking stays outside both, so a short window can't hide it (#139)", async () => {
    await withClaude();
    await click(picker());
    await tauri.resolve("claude_status", "ready");
    const list = $(".pick-menu > .eng-body > .pick-list")!;
    expect(list).not.toBeNull();
    expect($(".pick-menu > .eng-body > .eng-col[role=tablist]")).not.toBeNull();
    expect(labels(list)).toEqual(["Codex"]);
    expect(slider()).not.toBeNull();
    expect(slider()!.closest(".eng-body")).toBeNull();
    expect($(".gate-head")!.closest(".eng-body")).toBeNull();
    expect(slider()!.closest(".pick-menu")).toBe($(".pick-menu"));
    await click(claudeMark());
    expect(claudeMark()!.getAttribute("aria-selected")).toBe("true");
    expect(labels(list)).toEqual(["Claude"]);
    const claudeRows = [...list.querySelectorAll("[role=menuitemradio]")];
    expect(claudeRows.map((r) => r.textContent)).toEqual(["Claude Fable 5.2May cost extra on some Claude plans", "Claude Opus 5.6", "Claude Sonnet 5.6", "Claude Haiku 5.5"]);
    expect(rows().every((r) => r.closest(".pick-list") === list)).toBe(true);
  });

  test("Claude signed out: a dot on its mark, one row to sign in, no Claude models, and nothing signs in or starts until it is clicked", async () => {
    await withClaude();
    await click(picker());
    await tauri.resolve("claude_status", "signed_out");
    expect(claudeMark()!.querySelector(".dot")).not.toBeNull();
    await click(claudeMark());
    const list = $(".pick-menu .pick-list")!;
    expect(list.querySelector("[data-claude=out]")).not.toBeNull();
    expect(rows().some((r) => r.textContent?.startsWith("Claude"))).toBe(false);
    expect(tauri.count("claude_sign_in")).toBe(0);
    expect(tauri.count("chat_new_claude")).toBe(0);
  });

  test("a chat that has a turn is locked to Codex: the Claude mark is off with one line why, and Claude is not even asked about", async () => {
    await withClaude();
    await type("go");
    await key(box(), "Enter");
    await tauri.resolve("chat_send", "done");
    await click(picker());
    expect(labels($(".pick-menu .pick-list")!)).toEqual(["Codex"]);
    expect(claudeMark()!.getAttribute("aria-disabled")).toBe("true");
    expect(claudeMark()!.querySelector(".dot")).toBeNull();
    await click(claudeMark());
    expect(claudeMark()!.getAttribute("aria-selected")).toBe("false");
    expect($(".pick-menu .eng-note")!.textContent).toBe(T.model.lock.started("Claude"));
    expect(tauri.count("claude_status")).toBe(0);
  });

  describe("S18 L4: a chat with talk in it asks Rust whether it may move to Claude", () => {
    async function talked(options: unknown) {
      await withClaude();
      await type("go");
      await key(box(), "Enter");
      await tauri.resolve("chat_send", "done");
      await tauri.resolveAll("chat_engine_options", options);
    }
    test("unknown note history explains why Claude cannot join", async () => {
      await talked({ claude: false, why: "note_history_unknown", busy: false });
      await click(picker());
      expect(claudeMark()!.getAttribute("aria-disabled")).toBe("true");
      expect($(".pick-menu .eng-note")!.textContent).toBe("Claude can’t join this chat: it has no record of which notes it was sent (it may be from before an update). Start a new chat to use Claude.");
    });
    test("a folder chat: the Claude mark is off, and the line says it stays on Codex, before any tap", async () => {
      await talked({ claude: false, why: "folder", busy: false });
      await click(picker());
      expect(claudeMark()!.getAttribute("aria-disabled")).toBe("true");
      await click(claudeMark());
      expect($(".pick-menu .eng-note")!.textContent).toBe(T.model.lock.folder);
    });
    test("a note only Codex may see: the line names the note", async () => {
      await talked({ claude: false, why: "note", note: "Roadmap", busy: false });
      await click(picker());
      expect(claudeMark()!.getAttribute("aria-disabled")).toBe("true");
      await click(claudeMark());
      const note = $(".pick-menu .eng-note")!;
      expect(note.textContent).toBe(T.model.lock.note("Claude").join("“Roadmap”"));
      expect(note.querySelector("b")!.textContent).toContain("Roadmap");
    });
    test("a note that isn’t listed: the line says so and offers no permission to give", async () => {
      await talked({ claude: false, why: "note_unlisted", busy: false });
      await click(picker());
      expect(claudeMark()!.getAttribute("aria-disabled")).toBe("true");
      await click(claudeMark());
      const said = $(".pick-menu .eng-note")!.textContent!;
      expect(said).toContain("a note it used isn’t listed, so Thoth can’t check who may see it. Start a new chat to use Claude, or fix the Notes folder first.");
      expect(said).not.toContain("only Codex");
    });
    test("while Codex still answers: the mark is open and the line says the move waits for the reply", async () => {
      await withClaude();
      await type("go");
      await key(box(), "Enter");
      await click(picker());
      await tauri.resolveAll("chat_engine_options", { claude: true, busy: true }); // the menu asked as it opened
      await tauri.resolve("claude_status", "ready"); // and Claude's state, as it was shut before
      await click(claudeMark());
      expect($(".pick-menu .eng-note")!.textContent).toBe(T.model.switchWait);
    });
    test("when Rust says it can move: the Claude mark is open, with the line that it moves from the next message", async () => {
      await talked({ claude: true, busy: false });
      await click(picker());
      expect(claudeMark()!.getAttribute("aria-disabled")).toBeNull();
      await tauri.resolve("claude_status", "ready");
      await click(claudeMark());
      expect($(".pick-menu .eng-note")!.textContent).toBe(T.model.switchNow);
    });
  });

  test("reopening after viewing Claude starts on Codex with focus inside the menu", async () => {
    await withClaude();
    await click(picker());
    await tauri.resolve("claude_status", "ready");
    await click(claudeMark());
    await click(picker());
    await click(picker());
    await tauri.resolve("claude_status", "ready");
    expect(menu()!.contains(document.activeElement)).toBe(true);
    expect(labels($(".pick-list")!)).toEqual(["Codex"]);
    expect($('[role="tab"][aria-selected="true"]')!.getAttribute("aria-controls")).toBe($(".pick-list")!.id);
  });
  test("a chat that may not use Claude has the plain menu", async () => {
    await chat();
    await click(picker());
    expect(labels($(".pick-menu .pick-list")!)).toEqual([T.model.label]);
    expect($(".eng-col")).toBeNull();
    expect(tauri.count("claude_status")).toBe(0);
  });
});

// ---- S23: the Thinking slider in a Claude chat ----

describe("Claude's Thinking (S23)", () => {
  const LEVELS = ["low", "medium", "high", "xhigh", "max"].map((effort) => ({ effort, description: null }));
  const claudeModel = (id: string, name: string, defaultEffort: string | null, efforts = LEVELS) => ({ id, name, description: null, defaultEffort, isDefault: false, efforts });
  const CLAUDE = [
    claudeModel("claude-opus-5-5", "Claude Opus 5.5", "medium"),
    claudeModel("claude-sonnet-5-5", "Claude Sonnet 5.5", "high"),
    claudeModel("claude-haiku-5-5", "Claude Haiku 5.5", "medium"),
  ];
  const HAIKU = { pick: null, inUse: { model: "claude-haiku-5-5", effort: null } };
  const rowOf = (word: string) => $$('[role="menuitemradio"]').find((r) => r.textContent?.includes(word));

  /** A new chat that took Claude Haiku (the menu's Claude mark), with Rust's answers to Claude's list and the chat's values */
  async function claudeChat(list: unknown = CLAUDE, own: unknown = HAIKU) {
    host = document.createElement("div");
    document.body.append(host);
    root = createRoot(host);
    tauri = fake();
    await act(async () => root.render(<ChatPane api={tauri.api} active allowClaude />));
    await tauri.resolve("chat_start", { chat: "c", loaded: false, turns: [], lastTurn: 0 });
    await tauri.resolve("models_list", { models: MODELS });
    await tauri.resolveAll("chat_model", { pick: null, inUse: null });
    await click(picker());
    await tauri.resolve("claude_status", "ready");
    await click($('[role="tab"][data-provider="claude"]'));
    await click(rowOf("Haiku"));
    await tauri.resolve("chat_new_claude", { chat: "claude-1" });
    if (list === "fail") await tauri.reject("claude_models_list", "internal");
    else await tauri.resolve("claude_models_list", { models: list });
    await tauri.resolveAll("chat_model", own);
  }
  /** The chat has a turn: its model is the one it started with */
  async function started(own: unknown = HAIKU) {
    await type("go");
    await key(box(), "Enter");
    await tauri.resolve("chat_send", "done");
    await tauri.resolveAll("chat_model", own);
  }

  test("S37: a chat on a model its list lacks shows its own model, never the list's first or default one", async () => {
    await claudeChat(CLAUDE.slice(0, 2)); // Haiku is not in the list
    expect(label()).toBe("Claude Haiku 5.5");
    await click(picker());
    expect(rows().filter((r) => r.getAttribute("aria-checked") === "true").map((r) => r.textContent)).toEqual(["Claude Haiku 5.5"]);
    // an id the app doesn't know is named as itself; a Codex chat keeps its rule (the list's default)
    const list = readModels(CLAUDE, "claude");
    const inUse = { model: "claude-other-9", effort: null };
    expect(pickView(list, null, inUse, "claude")).toEqual({ kind: "locked", name: "claude-other-9", effort: null, loading: false });
    expect(pickView(list, null, inUse)!.kind).toBe("live");
  });

  test("an empty Claude chat: the pill reads <model> · <level> (the model's default), and nothing is sent until a pick", async () => {
    await claudeChat();
    expect(tauri.count("claude_models_list")).toBe(1);
    expect(label()).toBe("Claude Haiku 5.5Medium");
    expect(picker()!.getAttribute("aria-label")).toBe("Model: Claude Haiku 5.5, thinking: Medium. Change model");
    await click(picker());
    expect(menu()).not.toBeNull();
    expect(tauri.count("chat_model_set")).toBe(0);
  });

  test("the slider has the five levels of the model, with the shared words and one line on each; a step is a pick for this chat, applied from the next message", async () => {
    await claudeChat();
    await click(picker());
    expect($$(".gate-tk").map((t) => t.getAttribute("title"))).toEqual([
      "Low: Quickest answers, least thinking",
      "Medium: Balanced speed and depth",
      "High: Thinks harder, for most work",
      "Extra high: Thinks longer, for long, hard tasks",
      "Max: Thinks the most. Slowest, and uses the most of your Claude limits",
    ]);
    expect(slider()!.getAttribute("aria-valuetext")).toBe("Medium");
    slider()!.focus();
    await key(slider()!, "ArrowRight");
    await key(slider()!, "ArrowRight");
    expect(tauri.count("chat_model_set")).toBe(2);
    expect(setCall()).toEqual({ model: "claude-haiku-5-5", effort: "xhigh" });
    expect(label()).toBe("Claude Haiku 5.5Extra high");
    await key(slider()!, "End");
    expect(slider()!.getAttribute("aria-valuetext")).toBe("Max");
    expect(tauri.count("chat_new_claude")).toBe(1); // the chat is the same one
  });

  const ALL = [
    claudeModel("claude-fable-5-2", "Claude Fable 5.2", "high"),
    claudeModel("claude-opus-5-6", "Claude Opus 5.6", "medium"),
    claudeModel("claude-sonnet-5-6", "Claude Sonnet 5.6", "high"),
    claudeModel("claude-haiku-5-5", "Claude Haiku 5.5", "medium"),
    claudeModel("claude-opus-5-5", "Claude Opus 5.5", "medium"),
    claudeModel("claude-sonnet-5-5", "Claude Sonnet 5.5", "high"),
  ];
  const shown = () => rows().map((r) => [r.textContent, r.hasAttribute("disabled"), r.getAttribute("aria-checked")]);

  test("S37: a chat that has started picks another Claude model in the same menu: the menu stays open, focus goes to Thinking", async () => {
    await claudeChat(ALL);
    await started();
    await click(picker());
    expect(shown()).toEqual([
      ["Claude Fable 5.2May cost extra on some Claude plans", false, "false"],
      ["Claude Opus 5.6", false, "false"],
      ["Claude Sonnet 5.6", false, "false"],
      ["Claude Haiku 5.5", false, "true"],
    ]);
    expect(document.activeElement).toBe(rowOf("Haiku"));
    expect($(".pick-menu .eng-note")!.textContent).toBe("To use Codex, start a new chat.");
    await click(rowOf("Sonnet"));
    expect(setCall()).toEqual({ model: "claude-sonnet-5-6", effort: "medium" });
    expect(tauri.count("chat_new_claude")).toBe(1); // the one that made the chat: a pick makes no new chat
    await tauri.resolve("chat_model_set", { model: "claude-sonnet-5-6", effort: "medium" });
    expect(label()).toBe("Claude Sonnet 5.6Medium");
    expect(document.activeElement).toBe(slider());
    await key(slider()!, "Enter");
    expect(menu()).toBeNull();
    expect(document.activeElement).toBe(box());
  });

  test("S37: an older model keeps its row, and can be picked again, until a message has gone out on the new one", async () => {
    const older = { pick: null, inUse: { model: "claude-opus-5-5", effort: null } };
    await claudeChat(ALL, older);
    await started(older);
    await click(picker());
    const olderRow = "Claude Opus 5.5Older model. Once you switch, you can’t go back.";
    expect(shown()[4]).toEqual([olderRow, false, "true"]);
    await click(rowOf("Fable"));
    await tauri.resolve("chat_model_set", { model: "claude-fable-5-2", effort: "medium" });
    expect(shown()[4]).toEqual([olderRow, false, "false"]); // picked, nothing sent: still there to go back to
    await key(slider()!, "Enter");
    await type("again");
    await key(box(), "Enter");
    await click(picker());
    expect($(".pick-menu .eng-note")!.textContent).toBe("Claude is still answering. A new model starts after this reply.");
    await tauri.resolve("chat_send", "done");
    await tauri.resolveAll("chat_model", { pick: { model: "claude-fable-5-2", effort: "medium" }, inUse: { model: "claude-fable-5-2", effort: "medium" } });
    expect(rows().map((r) => r.textContent)).toEqual(["Claude Fable 5.2May cost extra on some Claude plans", "Claude Opus 5.6", "Claude Sonnet 5.6", "Claude Haiku 5.5"]);
    // the two messages and their replies: no line about the change of model
    expect([...host.querySelectorAll(".col > *")].map((e) => e.className)).toEqual(["you", "reply", "you", "reply latest"]);
  });

  test("S37: declined right after a change of model: the declined card, and the new model stays picked", async () => {
    await claudeChat(ALL);
    await started();
    await click(picker());
    await click(rowOf("Sonnet"));
    await tauri.resolve("chat_model_set", { model: "claude-sonnet-5-6", effort: "medium" });
    await key(slider()!, "Enter");
    await type("again");
    await key(box(), "Enter");
    await tauri.reject("chat_send", "claude_refused");
    await tauri.resolveAll("chat_model", { pick: { model: "claude-sonnet-5-6", effort: "medium" }, inUse: { model: "claude-haiku-5-5", effort: null } });
    expect($("[role=alert] h2")!.textContent).toBe(T.claude.refused.title);
    expect(label()).toBe("Claude Sonnet 5.6Medium");
  });

  test("a level Rust refused (bad_model) goes back to what Rust has", async () => {
    await claudeChat();
    await started();
    await click(picker());
    await key(slider()!, "ArrowRight");
    expect(label()).toBe("Claude Haiku 5.5High");
    await tauri.reject("chat_model_set", "bad_model");
    await tauri.resolveAll("chat_model", { pick: null, inUse: { model: "claude-haiku-5-5", effort: null } });
    expect(label()).toBe("Claude Haiku 5.5Medium");
  });

  test("the chat's saved pick is what the pill shows", async () => {
    await claudeChat(CLAUDE, { pick: { model: "claude-haiku-5-5", effort: "max" }, inUse: { model: "claude-haiku-5-5", effort: null } });
    expect(label()).toBe("Claude Haiku 5.5Max");
  });
  test("a model with no levels in Claude's list hides the slider and the level word", async () => {
    await claudeChat([claudeModel("claude-haiku-5-5", "Claude Haiku 5.5", null, []), ...CLAUDE.slice(0, 2)]);
    expect(label()).toBe("Claude Haiku 5.5");
    await click(picker());
    expect(slider()).toBeNull();
  });

  test("Claude's list failed: a started chat's pill stays the plain fixed label, as before", async () => {
    await claudeChat("fail");
    await started();
    expect(picker()).toBeNull();
    const fixed = $("span.pick-in")!;
    expect([fixed.textContent, fixed.hasAttribute("data-locked")]).toEqual(["Claude Haiku 5.5", true]);
  });
});
