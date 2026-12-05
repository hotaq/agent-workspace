import { expect, type Page } from "@playwright/test";
import { FRAME_LIMIT_MS, framePacing, waitForFrameCadence } from "./motion-pacing.ts";

const milliseconds = { "--t-fast": 120, "--t-move": 200, "--t-menu": 160 } as const;

type Target = {
  selector: string;
  token: keyof typeof milliseconds;
  property?: string; // A transition property; CSS animations use the existing fade keyframes.
};

/** Listen before the action so a short animation, including a reduced-motion regression, cannot be missed. */
export async function measureMotion(page: Page, targets: Target[], action: () => Promise<void>, reduced: boolean) {
  if (!reduced) await page.evaluate(waitForFrameCadence, FRAME_LIMIT_MS);
  const probe = await page.evaluateHandle((targets) => {
    const samples = targets.map((target) => ({
      ...target, tokenValue: getComputedStyle(document.documentElement).getPropertyValue(target.token).trim(),
      started: false, ended: false, elapsedStart: 0, duration: 0, lastFrame: 0, frames: 0, gaps: [] as number[],
    }));
    let raf = 0;
    const events = ["animationstart", "animationend", "transitionstart", "transitionend"];
    const onEvent = (event: Event) => {
      const element = event.target;
      if (!(element instanceof Element)) return;
      const motion = event as AnimationEvent | TransitionEvent;
      if (motion.pseudoElement) return;
      const name = "propertyName" in motion ? motion.propertyName : motion.animationName;
      const sample = samples.find((s) => (s.property ?? "fade") === name && element.matches(s.selector));
      if (!sample || sample.ended) return;
      if (event.type.endsWith("start") && !sample.started) {
        sample.started = true;
        sample.elapsedStart = motion.elapsedTime;
        sample.lastFrame = performance.now();
      } else if (sample.started && event.type.endsWith("end")) {
        sample.ended = true;
        sample.duration = (motion.elapsedTime - sample.elapsedStart) * 1000;
        sample.gaps.push(Math.max(0, performance.now() - sample.lastFrame));
      }
    };
    const onFrame = () => {
      // Use the same clock as the event handlers. The rAF timestamp can precede
      // an animationstart delivered just before this callback in the same frame.
      const time = performance.now();
      for (const s of samples) {
        if (!s.started || s.ended) continue;
        s.gaps.push(time - s.lastFrame);
        s.lastFrame = time;
        s.frames++;
      }
      raf = requestAnimationFrame(onFrame);
    };
    for (const event of events) document.addEventListener(event, onEvent, true);
    raf = requestAnimationFrame(onFrame);
    return {
      samples,
      stop() {
        cancelAnimationFrame(raf);
        for (const event of events) document.removeEventListener(event, onEvent, true);
      },
    };
  }, targets);

  try {
    await action();
    if (reduced) {
      const states = await probe.evaluate(async ({ samples }) => {
        // Let WebKit render the new elements and deliver any CSS motion events.
        for (let frame = 0; frame < 2; frame++) await new Promise(requestAnimationFrame);
        return samples.map((s) => {
          const element = document.querySelector(s.selector);
          const style = element && getComputedStyle(element);
          return {
            found: !!element, started: s.started, running: element?.getAnimations().length,
            animation: style?.animationName, transition: style?.transitionProperty,
          };
        });
      });
      for (const [i, state] of states.entries()) {
        expect(state, targets[i].selector).toEqual({
          found: true, started: false, running: 0, animation: "none", transition: "none",
        });
      }
      console.log(`Reduced motion: ${targets.map((target) => target.selector).join(", ")} — 0 animations`);
      return;
    }

    await expect.poll(() => probe.evaluate(({ samples }) =>
      samples.filter((s) => s.ended).map((s) => s.selector),
    ), { timeout: 2000, message: "All measured animations reach their end" }).toEqual(targets.map((target) => target.selector));

    const ci = process.env.CI === "true";
    for (const { selector, token, tokenValue, duration, gaps, frames } of await probe.evaluate((p) => p.samples)) {
      const tokenMs = parseFloat(tokenValue) * (tokenValue.endsWith("ms") ? 1 : 1000);
      const { maxGap, slowGaps, passes } = framePacing(gaps, ci);
      const timing = `max gap ${maxGap.toFixed(1)} ms, ${slowGaps} over ${FRAME_LIMIT_MS} ms [${gaps.map((gap) => gap.toFixed(1)).join(", ")}]`;
      console.log(`Motion ${selector}: ${duration.toFixed(1)} ms, ${frames} frames, ${timing}`);
      expect(tokenMs, token).toBe(milliseconds[token]);
      expect(Math.abs(duration - tokenMs), selector).toBeLessThanOrEqual(5);
      expect(frames, selector).toBeGreaterThanOrEqual(2);
      expect(passes, `${selector} frame pacing: ${timing}`).toBe(true);
    }
  } finally {
    await probe.evaluate((p) => p.stop());
    await probe.dispose();
  }
}
