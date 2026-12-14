// S19: asking Codex to compact the chat's context: Rust `chat_compact` (`thread/compact/start`). `api` is scoped to the chat.
// Success shows its own line: Rust emits `chat://compacted` (COMPACTED) and the screen draws the divider from that, not from here.
import type { Api } from "./chat.ts";

/** Rust `CodexError::kind()` of what `chat_compact` can reject with; `failed` is any other answer (a throw, an unknown kind) */
export const COMPACT_KINDS = ["busy", "not_open", "unsupported", "rpc", "turn_failed", "stopped", "compaction_not_started"] as const;
export type CompactKind = (typeof COMPACT_KINDS)[number] | "failed";
export type CompactResult = { ok: true } | { ok: false; kind: CompactKind };

export async function compactCodex(api: Api): Promise<CompactResult> {
  try {
    await api.invoke<void>("chat_compact");
    return { ok: true };
  } catch (e) {
    const kind = (e as { kind?: unknown } | null)?.kind;
    return { ok: false, kind: COMPACT_KINDS.find((k) => k === kind) ?? "failed" };
  }
}
