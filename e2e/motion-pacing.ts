export const FRAME_LIMIT_MS = 55;
const CI_STALL_LIMIT_MS = 85; // About five 60 Hz intervals. Even one stall beyond this fails.

export function framePacing(gaps: readonly number[], ci: boolean) {
  const maxGap = Math.max(0, ...gaps);
  const slowGaps = gaps.filter((gap) => gap > FRAME_LIMIT_MS).length;
  const passes = ci ? slowGaps <= 1 && maxGap <= CI_STALL_LIMIT_MS : slowGaps === 0;
  return { maxGap, slowGaps, passes };
}

// Runs in the browser before the test action. No warm-up frames count toward the animation.
export function waitForFrameCadence(maxGap: number) {
  return new Promise<void>((resolve, reject) => {
    let previous: number | undefined;
    let steady = 0;
    let raf = 0;
    const timeout = setTimeout(() => {
      cancelAnimationFrame(raf);
      reject(new Error("WebKit frame cadence did not settle within 2 s"));
    }, 2000);
    const tick = (time: number) => {
      const gap = previous === undefined ? 0 : time - previous;
      steady = gap > 0 && gap <= maxGap ? steady + 1 : 0;
      previous = time;
      if (steady === 2) {
        clearTimeout(timeout);
        resolve();
      } else {
        raf = requestAnimationFrame(tick);
      }
    };
    raf = requestAnimationFrame(tick);
  });
}
