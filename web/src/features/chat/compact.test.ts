import { describe, expect, test, vi } from "vitest";
import type { Api } from "./chat.ts";
import { COMPACT_KINDS, compactCodex } from "./compact.ts";

const api = (invoke: Api["invoke"]) => ({ invoke }) as Api;

describe("compactCodex (S19: Rust chat_compact)", () => {
  test("asks Rust once with no arguments of its own (the api is scoped to the chat); success is ok", async () => {
    const invoke = vi.fn().mockResolvedValue(null);
    expect(await compactCodex(api(invoke))).toEqual({ ok: true });
    expect(invoke).toHaveBeenCalledExactlyOnceWith("chat_compact");
  });

  test.each(COMPACT_KINDS)("Rust kind %s comes back as is", async (kind) => {
    const invoke = vi.fn().mockRejectedValue({ kind, message: "x", chat: "c" });
    expect(await compactCodex(api(invoke))).toEqual({ ok: false, kind });
  });

  test("the seven kinds Rust can answer are all handled", () => {
    expect([...COMPACT_KINDS]).toEqual(["busy", "not_open", "unsupported", "rpc", "turn_failed", "stopped", "compaction_not_started"]);
  });

  test.each([
    ["an unknown kind", { kind: "protocol", message: "x" }],
    ["a kind that is not text", { kind: 7 }],
    ["an Error", new Error("boom")],
    ["a string", "boom"],
    ["null", null],
    ["undefined", undefined],
  ])("%s is failed", async (_n, e) => {
    const invoke = vi.fn().mockRejectedValue(e);
    expect(await compactCodex(api(invoke))).toEqual({ ok: false, kind: "failed" });
  });
});
