// S19: asking Codex to compact the chat's context. ONE function so PR 2 (the Rust `thread/compact/start`) swaps it in one place.
// Until that command exists nothing is sent anywhere: the answer is "not_ready" and the box says so (copy: UX/UI).
import type { Api } from "./chat.ts";

export type CompactResult = { ok: true } | { ok: false; kind: "not_ready" | "failed" };

// eslint-disable-next-line @typescript-eslint/no-unused-vars -- `api` is what PR 2 calls the Rust command with
export async function compactCodex(_api: Api): Promise<CompactResult> {
  return { ok: false, kind: "not_ready" };
}
