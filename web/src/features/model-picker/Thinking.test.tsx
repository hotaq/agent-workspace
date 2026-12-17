// S14: the Thinking slider alone (Thinking.tsx): its roles, keys, a press and a drag. Sample efforts only.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { Thinking, stepAt } from "./Thinking.tsx";
import { T } from "../../copy/strings.ts";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const E3 = [{ effort: "low", description: null }, { effort: "medium", description: "Balanced" }, { effort: "high", description: null }];
const E5 = ["minimal", "low", "medium", "high", "xhigh"].map((effort) => ({ effort, description: null }));

let root: Root;
let host: HTMLDivElement;
const $ = <E extends Element = HTMLElement>(sel: string) => host.querySelector<E>(sel);
const slider = () => $("[role=slider]")!;
let steps: string[];
let done: number;

async function show(efforts = E3, value: string | null = "high") {
  steps = [];
  done = 0;
  await act(async () => root.render(<Thinking efforts={efforts} value={value} onStep={(e) => steps.push(e)} onDone={() => done++} />));
}
async function key(k: string) {
  const e = new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true });
  await act(async () => slider().dispatchEvent(e));
  return e;
}
/** A pointer event with a position (happy-dom has no PointerEvent coordinates, so they are set on the event) */
async function pointer(type: string, x: number, button = 0) {
  const e = new MouseEvent(type, { bubbles: true, cancelable: true, clientX: x, button });
  Object.assign(e, { pointerId: 1 });
  await act(async () => slider().dispatchEvent(e));
}

beforeEach(() => {
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
});
afterEach(async () => {
  await act(async () => root.unmount());
  host.remove();
  vi.restoreAllMocks();
});

describe("the Thinking slider", () => {
  test("a slider with one stop per effort, the chosen word on the head row, the logo as its thumb", async () => {
    await show();
    expect($(".gate-head")!.textContent).toBe(`${T.model.thinking}High`);
    const s = slider();
    expect([s.getAttribute("aria-valuemin"), s.getAttribute("aria-valuemax"), s.getAttribute("aria-valuenow"), s.getAttribute("aria-valuetext"), s.tabIndex]).toEqual(["0", "2", "2", "High", 0]);
    expect(s.getAttribute("aria-labelledby")).toBe($(".gate-head span")!.id);
    expect(s.style.getPropertyValue("--n")).toBe("3");
    expect(s.style.getPropertyValue("--v")).toBe("2");
    expect([...s.querySelectorAll(".gate-tk")].map((t) => [t.getAttribute("title"), t.hasAttribute("data-on")])).toEqual([["Low", true], ["Medium: Balanced", true], ["High", true]]);
    expect(s.querySelector(".gate-th svg.mark-brand")!.getAttribute("width")).toBe("22");
    await show(E3, "low");
    expect([...slider().querySelectorAll(".gate-tk")].map((t) => t.hasAttribute("data-on"))).toEqual([true, false, false]);
    expect(slider().getAttribute("aria-valuetext")).toBe("Low");
  });

  test("an effort the list doesn't have starts at the lowest stop; the words are the shared ones (Extra high)", async () => {
    await show(E5, "nonsense");
    expect(slider().getAttribute("aria-valuenow")).toBe("0");
    await show(E5, "xhigh");
    expect([slider().getAttribute("aria-valuetext"), $(".gate-v")!.textContent]).toEqual(["Extra high", "Extra high"]);
  });

  test("one effort: the head row only; no efforts: nothing", async () => {
    await show([E3[1]], "medium");
    expect($(".gate-head")!.textContent).toBe(`${T.model.thinking}Medium`);
    expect($("[role=slider]")).toBeNull();
    await show([], null);
    expect(host.innerHTML).toBe("");
  });

  test("keys: Left/Down lower, Right/Up higher, Home and End; the ends stay; each step is one pick and none closes", async () => {
    await show(E5, "medium");
    await key("ArrowLeft");
    await key("ArrowDown");
    await key("ArrowRight");
    await key("ArrowUp");
    await key("Home");
    await key("End");
    expect(steps).toEqual(["low", "low", "high", "high", "minimal", "xhigh"]); // the value is a prop (fixed here): each key steps from "medium"
    await show(E5, "xhigh");
    await key("ArrowRight");
    await key("End");
    await show(E5, "minimal");
    await key("ArrowLeft");
    await key("Home");
    expect(steps).toEqual([]); // the same stop is not picked again
    expect(done).toBe(0);
    const stopped = await key("ArrowRight");
    expect([stopped.defaultPrevented, steps]).toEqual([true, ["low"]]);
  });

  test("Enter is done and picks nothing; other keys do nothing and are left alone", async () => {
    await show();
    const enter = await key("Enter");
    expect([enter.defaultPrevented, steps, done]).toEqual([true, [], 1]);
    const tab = await key("Tab");
    const x = await key("x");
    expect([tab.defaultPrevented, x.defaultPrevented, done]).toEqual([false, false, 1]);
  });

  test("the step under a pointer: the first and last stops sit 11 px in, in between they are evenly spaced", () => {
    expect([-5, 0, 11, 40, 100].map((x) => stepAt(x, 222, 3))).toEqual([0, 0, 0, 0, 1]);
    expect([100, 111, 200, 211, 500].map((x) => stepAt(x, 222, 3))).toEqual([1, 1, 2, 2, 2]);
    // five stops over 200 px of track: 50 px apart
    expect([11, 35, 36, 85, 160, 186, 211].map((x) => stepAt(x, 222, 5))).toEqual([0, 0, 1, 1, 3, 4, 4]);
    expect([stepAt(5, 20, 3), stepAt(5, 100, 1), stepAt(5, 0, 4)]).toEqual([0, 0, 0]); // no room, one stop: never NaN
  });

  test("a press or a drag only moves the mark; letting go picks the stop it is on and is not done (the menu stays open)", async () => {
    await show(E5, "medium");
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({ left: 100, width: 222, top: 0, right: 322, bottom: 32, height: 32, x: 100, y: 0, toJSON() {} });
    vi.spyOn(HTMLElement.prototype, "setPointerCapture").mockImplementation(() => {});
    await pointer("pointerdown", 100 + 11 + 150); // 150/200 of the track: the 4th stop
    expect([steps, done, slider().getAttribute("aria-valuetext")]).toEqual([[], 0, "High"]); // shown, not picked
    await pointer("pointermove", 100 + 11 + 200);
    await pointer("pointermove", 100 + 11 + 205);
    expect([steps, slider().getAttribute("aria-valuetext"), $(".gate-v")!.textContent]).toEqual([[], "Extra high", "Extra high"]);
    await pointer("pointerup", 0);
    expect([steps, done]).toEqual([["xhigh"], 0]);
    await pointer("pointermove", 100 + 11); // not dragging any more
    expect(steps).toEqual(["xhigh"]);
  });

  test("a press let go on the stop that is already picked picks nothing and is not done; a cancelled drag picks nothing and the mark goes back", async () => {
    await show(E5, "medium");
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({ left: 100, width: 222, top: 0, right: 322, bottom: 32, height: 32, x: 100, y: 0, toJSON() {} });
    vi.spyOn(HTMLElement.prototype, "setPointerCapture").mockImplementation(() => {});
    await pointer("pointerdown", 100 + 11 + 100); // the middle: "medium"
    await pointer("pointerup", 0);
    expect([steps, done]).toEqual([[], 0]);
    await pointer("pointerdown", 100 + 11); // the lowest
    expect(slider().getAttribute("aria-valuetext")).toBe("Minimal");
    await pointer("pointercancel", 0);
    expect([steps, done, slider().getAttribute("aria-valuetext")]).toEqual([[], 0, "Medium"]);
    await pointer("pointerup", 0); // nothing is held any more
    expect([steps, done]).toEqual([[], 0]);
  });

  test("a press with another button, or a move with no press, does nothing", async () => {
    await show(E5, "medium");
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({ left: 0, width: 222, top: 0, right: 222, bottom: 32, height: 32, x: 0, y: 0, toJSON() {} });
    await pointer("pointermove", 11);
    await pointer("pointerdown", 11, 2);
    await pointer("pointerup", 11);
    expect([steps, done]).toEqual([[], 0]);
  });
});

describe("a list of efforts that changes under a press (Tester, #107 round 2)", () => {
  test("the press is over: nothing is picked, the mark is read from the new list only, and a late release picks nothing", async () => {
    await show(E5, "medium");
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({ left: 100, width: 222, top: 0, right: 322, bottom: 32, height: 32, x: 100, y: 0, toJSON() {} });
    const release = vi.fn();
    vi.spyOn(HTMLElement.prototype, "setPointerCapture").mockImplementation(() => {});
    vi.spyOn(HTMLElement.prototype, "releasePointerCapture").mockImplementation(release);
    await pointer("pointerdown", 100 + 11 + 150); // the 4th step of five
    expect(slider().getAttribute("aria-valuetext")).toBe("High");
    await act(async () => root.render(<Thinking efforts={E5.slice(0, 2)} value="low" onStep={(e) => steps.push(e)} onDone={() => done++} />)); // the list of this model shrank
    expect([slider().getAttribute("aria-valuetext"), release.mock.calls.length, steps]).toEqual(["Low", 1, []]);
    await pointer("pointerup", 0);
    expect(steps).toEqual([]);
    // even before the effect ran, nothing past the end is read
    await act(async () => root.render(<Thinking efforts={E5.slice(0, 1)} value="low" onStep={(e) => steps.push(e)} onDone={() => done++} />));
    expect($(".gate-v")!.textContent).toBe("Minimal");
  });
});
