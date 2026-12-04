import { expect, test } from "vitest";
import { framePacing } from "../e2e/motion-pacing.ts";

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
