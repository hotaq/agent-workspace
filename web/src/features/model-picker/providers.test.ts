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
  it("an empty Claude chat may go back to Codex", () => {
    expect(lockReason(base({ claude: true }), "codex")).toBeNull();
    expect(lockReason(base({ claude: true, phase: "start_error" }), "codex")).toBeNull();
  });
  it.each([
    ["a saved Claude chat opening", { claude: true, opening: true }],
    ["a Claude chat with a turn", { claude: true, turns: 1 }],
  ] as const)("%s stays with Claude: Codex says started", (_n, over) => {
    expect(lockReason(base(over), "codex")).toBe("started");
  });
  it.each(["starting", "working"] as const)("a %s Claude chat cannot go back yet: busy", (phase) => {
    expect(lockReason(base({ claude: true, phase }), "codex")).toBe("busy");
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
    it("an empty Claude chat: Codex is open (its mark moves the chat back), Claude is current and keeps its model", () => {
      const onChooseCodex = vi.fn();
      const p = providersFor(base({ claude: true, onChooseCodex }));
      const [codex, claude] = [p.list[0]!, p.list[1]!];
      expect(p.current).toBe("claude");
      expect(codex.locked).toBe(false);
      expect(codex.switchTo).toBe(onChooseCodex);
      expect(claude.locked).toBe(false);
      expect(claude.choose).not.toBeNull(); // an empty Claude chat may take another Claude model
      expect(p.lock).toBeNull();
      expect(p.canSwitch).toBe(true);
    });
    it("an empty Claude chat marks its own model and picking another one asks for it by id and name", () => {
      const onChooseClaude = vi.fn();
      const claude = providersFor(base({ claude: true, claudeModel: "Claude Sonnet 5.5", onChooseClaude })).list[1]!;
      expect(claude.selected).toBe("claude-sonnet-5-5");
      claude.choose!("claude-haiku-5-5");
      expect(onChooseClaude).toHaveBeenCalledWith("claude-haiku-5-5", "Claude Haiku 5.5");
    });
    it("a new Codex chat marks no Claude model", () => {
      expect(providersFor(base({ claudeModel: "Claude Sonnet 5.5" })).list[1]!.selected).toBeNull();
    });
    it.each([
      ["a Claude chat with a turn", { claude: true, turns: 1 }],
      ["a saved Claude chat opening", { claude: true, opening: true }],
      ["a Claude chat that is answering", { claude: true, phase: "working" }],
    ] as const)("%s keeps its model: no Claude model can be picked", (_n, over) => {
      expect(providersFor(base({ ...over, claudeModel: "Claude Sonnet 5.5" })).list[1]!.choose).toBeNull();
    });
    it("a Claude chat with no way back given keeps Codex locked", () => {
      const p = providersFor(base({ claude: true }));
      expect(p.list[0]!.locked).toBe(true);
      expect(p.list[0]!.switchTo).toBeNull();
      expect(p.canSwitch).toBe(false);
    });
    it("a Claude chat with a turn: Codex locked and says started", () => {
      const p = providersFor(base({ claude: true, turns: 1, onChooseCodex: vi.fn() }));
      expect(p.list[0]!.locked).toBe(true);
      expect(p.list[0]!.switchTo).toBeNull();
      expect(p.lock).toEqual({ why: "started", provider: "codex" });
      expect(p.canSwitch).toBe(false);
    });
    it("a Codex chat never gets a way back to Codex", () => {
      expect(providersFor(base({ onChooseCodex: vi.fn() })).list[0]!.switchTo).toBeNull();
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
