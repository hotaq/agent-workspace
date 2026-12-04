export const FRAME_LIMIT_MS = 55;
const CI_STALL_LIMIT_MS = 85; // About five 60 Hz intervals. Even one stall beyond this fails.

export function framePacing(gaps: readonly number[], ci: boolean) {
  const maxGap = Math.max(0, ...gaps);
  const slowGaps = gaps.filter((gap) => gap > FRAME_LIMIT_MS).length;
  const passes = ci ? slowGaps <= 1 && maxGap <= CI_STALL_LIMIT_MS : slowGaps === 0;
  return { maxGap, slowGaps, passes };
}
