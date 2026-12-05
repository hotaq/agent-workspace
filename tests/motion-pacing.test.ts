import { afterEach, expect, test, vi } from "vitest";
import { FRAME_LIMIT_MS, framePacing, waitForFrameCadence } from "../e2e/motion-pacing.ts";

afterEach(() => {
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

function controlFrames() {
  let frame: FrameRequestCallback | undefined;
  vi.stubGlobal("requestAnimationFrame", (next: FrameRequestCallback) => {
    frame = next;
    return 1;
  });
  const cancel = vi.fn();
  vi.stubGlobal("cancelAnimationFrame", cancel);
  return {
    tick(time: number) {
      const next = frame;
      frame = undefined;
      next?.(time);
    },
    cancel,
  };
}

test("CI tolerates one late frame like the 69 ms spike on #72", () => {
  expect(framePacing([25, 69, 26], true)).toEqual({ maxGap: 69, slowGaps: 1, passes: true });
});

test("CI still rejects repeated slow frames and one long stall", () => {
  expect(framePacing([57, 56, 7], true)).toEqual({ maxGap: 57, slowGaps: 2, passes: false });
  expect(framePacing([86, 16, 18], true)).toEqual({ maxGap: 86, slowGaps: 1, passes: false });
});

test("local WebKit keeps the 55 ms limit for every frame", () => {
  expect(framePacing([25, 69, 26], false).passes).toBe(false);
  expect(framePacing([33, 55, 32], false).passes).toBe(true);
});

test("warm-up waits for two consecutive normal intervals after a late frame", async () => {
  const { tick } = controlFrames();
  const settled = vi.fn();
  const ready = waitForFrameCadence(FRAME_LIMIT_MS).then(settled);
  for (const time of [0, 17, 130, 147]) tick(time);
  await Promise.resolve();
  expect(settled).not.toHaveBeenCalled();
  tick(164);
  await ready;
  expect(settled).toHaveBeenCalledOnce();
});

test("warm-up fails and cancels its request when WebKit does not deliver frames", async () => {
  vi.useFakeTimers();
  const { cancel } = controlFrames();
  const stopped = expect(waitForFrameCadence(FRAME_LIMIT_MS)).rejects.toThrow("WebKit frame cadence");
  await vi.runAllTimersAsync();
  await stopped;
  expect(cancel).toHaveBeenCalledWith(1);
});
