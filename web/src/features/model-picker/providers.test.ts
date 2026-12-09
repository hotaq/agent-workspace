import { describe, expect, it, vi } from "vitest";
import { type ClaudeStatus, CLAUDE_MODELS, type ProvidersInput, canMoveToClaude, claudeModelName, claudeSetup, lockReason, providersFor } from "./providers.ts";

const names = { codex: "Codex", claude: "Claude" };
/** A new, empty Codex chat that is ready, Claude allowed and signed in */
const base = (over: Partial<ProvidersInput> = {}): ProvidersInput => ({
  allowClaude: true, opening: false, turns: 0, folder: false, claude: false, phase: "ready", claudeStatus: "ready", refolding: false, names,
  onChooseClaude: () => {}, onDownloadClaude: () => {}, onSignInClaude: () => {}, ...over,
});
const claudeOf = (i: ProvidersInput) => providersFor(i).list.find((p) => p.id === "claude");

describe("lockReason: when a chat may take another engine", () => {
  it("a new empty chat may take Claude", () => {
    expect(lockReason(base(), "claude")).toBeNull();
    expect(canMoveToClaude(base())).toBe(true);
  });
  it("the engine a chat is on is never locked", () => {
    expect(lockReason(base(), "codex")).toBeNull();
    expect(lockReason(base({ claude: true, turns: 3 }), "claude")).toBeNull();
  });
  it.each([
    ["a saved chat opening", { opening: true }],
    ["a chat with a turn", { turns: 1 }],
  ] as const)("%s is locked as started", (_n, over) => {
    expect(lockReason(base(over), "claude")).toBe("started");
    expect(canMoveToClaude(base(over))).toBe(false);
  });
  it("a Claude chat is locked to Claude: Codex says started, even when still empty", () => {
    expect(lockReason(base({ claude: true }), "codex")).toBe("started");
  });
  it("a folder chat cannot take Claude (Claude has no folder), with its own reason", () => {
    expect(lockReason(base({ folder: true }), "claude")).toBe("folder");
    expect(canMoveToClaude(base({ folder: true }))).toBe(false);
  });
  it("started wins over folder", () => {
    expect(lockReason(base({ folder: true, turns: 2 }), "claude")).toBe("started");
  });
  it.each(["starting", "working"] as const)("a %s chat is busy", (phase) => {
    expect(lockReason(base({ phase }), "claude")).toBe("busy");
  });
  it("a chat whose start failed may still switch (nothing is running)", () => {
    expect(lockReason(base({ phase: "start_error" }), "claude")).toBeNull();
  });
  it("no Claude allowed: canMoveToClaude is false whatever else", () => {
    expect(canMoveToClaude(base({ allowClaude: false }))).toBe(false);
  });
});

describe("claudeSetup: the one step before Claude can be used", () => {
  const cases: [ClaudeStatus | null, string | null][] = [
    ["ready", null], ["not_downloaded", "download"], ["signed_out", "sign_in"], ["failed", "failed"],
    ["downloading", "downloading"], ["signing_in", "signing_in"], ["unsupported", "unsupported"], [null, "checking"],
  ];
  it.each(cases)("%s -> %s", (status, kind) => expect(claudeSetup(status)).toBe(kind));
});

describe("claudeModelName", () => {
  it("names each Claude model and nothing else", () => {
    for (const [id, name] of CLAUDE_MODELS) expect(claudeModelName(id)).toBe(name);
    expect(claudeModelName("gpt-x")).toBeNull();
  });
});

describe("providersFor", () => {
  it("lists Codex first, then Claude when allowed", () => {
    expect(providersFor(base()).list.map((p) => p.id)).toEqual(["codex", "claude"]);
    expect(providersFor(base({ allowClaude: false })).list.map((p) => p.id)).toEqual(["codex"]);
  });
  it("Codex is the chat's engine: its models come from the model list, not from here", () => {
    const codex = providersFor(base()).list[0]!;
    expect(codex).toMatchObject({ id: "codex", name: "Codex", status: "ready", locked: false, models: null, choose: null, setup: null });
  });
  it("a new chat with Claude ready: Claude lists its models and picking one passes id and name", () => {
    const onChooseClaude = vi.fn();
    const p = providersFor(base({ onChooseClaude }));
    const c = p.list[1]!;
    expect(c).toMatchObject({ status: "ready", locked: false, setup: null });
    expect(c.models?.map((m) => m.id)).toEqual(CLAUDE_MODELS.map(([id]) => id));
    c.choose?.("claude-sonnet-5-5");
    expect(onChooseClaude).toHaveBeenCalledWith("claude-sonnet-5-5", "Claude Sonnet 5.5");
    expect(p).toMatchObject({ current: "codex", lock: null, canSwitch: true });
  });
  it("an unknown model id still goes on, named by its id", () => {
    const onChooseClaude = vi.fn();
    claudeOf(base({ onChooseClaude }))?.choose?.("claude-new");
    expect(onChooseClaude).toHaveBeenCalledWith("claude-new", "claude-new");
  });

  describe("Claude not ready: no models, one step, nothing done for the owner", () => {
    it.each<[ClaudeStatus | null, string, boolean]>([
      ["not_downloaded", "download", true], ["signed_out", "sign_in", true], ["failed", "failed", true],
      ["downloading", "downloading", false], ["signing_in", "signing_in", false], ["unsupported", "unsupported", false], [null, "checking", false],
    ])("%s -> setup %s (acts: %s)", (status, kind, acts) => {
      const c = claudeOf(base({ claudeStatus: status }))!;
      expect(c.status).toBe("needs");
      expect(c.models).toBeNull();
      expect(c.choose).toBeNull();
      expect(c.setup?.kind).toBe(kind);
      expect(c.setup?.act !== null).toBe(acts);
    });
    it("making the download and the sign-in are separate acts; nothing runs on its own", () => {
      const onDownloadClaude = vi.fn();
      const onSignInClaude = vi.fn();
      const onChooseClaude = vi.fn();
      const i = { onDownloadClaude, onSignInClaude, onChooseClaude };
      claudeOf(base({ ...i, claudeStatus: "not_downloaded" }));
      claudeOf(base({ ...i, claudeStatus: "signed_out" }));
      expect(onDownloadClaude).not.toHaveBeenCalled();
      expect(onSignInClaude).not.toHaveBeenCalled();
      claudeOf(base({ ...i, claudeStatus: "not_downloaded" }))?.setup?.act?.();
      expect(onDownloadClaude).toHaveBeenCalledTimes(1);
      claudeOf(base({ ...i, claudeStatus: "failed" }))?.setup?.act?.();
      expect(onDownloadClaude).toHaveBeenCalledTimes(2);
      claudeOf(base({ ...i, claudeStatus: "signed_out" }))?.setup?.act?.();
      expect(onSignInClaude).toHaveBeenCalledTimes(1);
      expect(onChooseClaude).not.toHaveBeenCalled();
    });
  });

  describe("a started chat is locked to its engine", () => {
    it("a Codex chat with turns: Claude locked, says started, cannot switch", () => {
      const p = providersFor(base({ turns: 2 }));
      expect(p.list[1]!.locked).toBe(true);
      expect(p.list[0]!.locked).toBe(false);
      expect(p.lock).toEqual({ why: "started", provider: "claude" });
      expect(p.canSwitch).toBe(false);
    });
    it("a saved chat opening is locked the same way", () => {
      expect(providersFor(base({ opening: true })).lock).toEqual({ why: "started", provider: "claude" });
    });
    it("a Claude chat: Codex locked and says started, even when empty; Claude is current", () => {
      const p = providersFor(base({ claude: true }));
      expect(p.current).toBe("claude");
      expect(p.list.find((x) => x.id === "codex")?.locked).toBe(true);
      expect(p.list.find((x) => x.id === "claude")?.locked).toBe(false);
      expect(p.lock).toEqual({ why: "started", provider: "codex" });
      expect(p.canSwitch).toBe(false);
    });
    it("a folder chat: Claude locked with the folder reason", () => {
      const p = providersFor(base({ folder: true }));
      expect(p.lock).toEqual({ why: "folder", provider: "claude" });
      expect(p.canSwitch).toBe(false);
    });
    it("a busy chat (starting, working) is locked without a reason to show", () => {
      for (const phase of ["starting", "working"] as const) {
        const p = providersFor(base({ phase }));
        expect(p.list[1]!.locked).toBe(true);
        expect(p.lock).toBeNull();
        expect(p.canSwitch).toBe(false);
      }
    });
    it("no Claude allowed: nothing to switch to, nothing locked, no reason", () => {
      const p = providersFor(base({ allowClaude: false }));
      expect(p).toMatchObject({ canSwitch: false, lock: null });
    });
    it("Claude not ready is not locked: the row is there to set it up", () => {
      const p = providersFor(base({ claudeStatus: "signed_out" }));
      expect(p.list[1]!.locked).toBe(false);
      expect(p.canSwitch).toBe(true);
    });
  });

  it("refolding disables every row but changes no lock", () => {
    const p = providersFor(base({ refolding: true }));
    expect(p.list.every((x) => x.disabled)).toBe(true);
    expect(p.canSwitch).toBe(true);
  });
  it("a refresh hook and a focus key follow the status", () => {
    const onOpenClaude = vi.fn();
    const c = claudeOf(base({ onOpenClaude, claudeStatus: "downloading" }))!;
    expect(c.onOpen).toBe(onOpenClaude);
    expect(c.focusKey).toBe("downloading");
  });
});
