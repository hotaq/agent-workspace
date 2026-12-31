// S16: the providers (engines) a chat can use, and the rules for which of them this chat may pick. Logic only: no
// markup; its one piece of copy is the line on a model's row. The model menu (ModelPicker.tsx) draws what this gives it; ChatPane passes in what it knows.
// To add a provider: one entry in `providersFor` (and its models); the rules below do not change.
import type { Phase } from "../../app/ChatPane.tsx";
import type { SwitchOptions } from "../chat/chat.ts";
import { T } from "../../copy/strings.ts";

export type ProviderId = "codex" | "claude";

/** What Rust says about the Claude program on this Mac (`claude_status`) */
export type ClaudeStatus = "not_downloaded" | "downloading" | "signed_out" | "signing_in" | "ready" | "failed" | "unsupported";

/** The Claude models the menus offer: the ids Rust takes (`chat_new_claude`), the names the screen shows */
export const CLAUDE_MODELS = [
  ["claude-fable-5-2", "Claude Fable 5.2"],
  ["claude-opus-5-6", "Claude Opus 5.6"],
  ["claude-sonnet-5-6", "Claude Sonnet 5.6"],
  ["claude-haiku-5-5", "Claude Haiku 5.5"],
] as const;
/** Not offered any more; a chat or a bot that is on one keeps it, with its name and its row (S37) */
const EARLIER = [
  ["claude-opus-5-5", "Claude Opus 5.5"],
  ["claude-sonnet-5-5", "Claude Sonnet 5.5"],
] as const;
const KNOWN = [...CLAUDE_MODELS, ...EARLIER];

export const isOlderClaudeModel = (id: string | null | undefined): boolean => EARLIER.some(([m]) => m === id);
/** The name of a Claude model id, or null for one this version does not know */
export const claudeModelName = (id: string | null | undefined): string | null => KNOWN.find(([m]) => m === id)?.[1] ?? null;
export const claudeModelId = (name: string | null | undefined): string | undefined => KNOWN.find(([, n]) => n === name)?.[0];
/** The rows of a list of Claude models: the offered ones, and the one `current` is on when it is an earlier one */
export const claudeModels = (current: string | null | undefined): { id: string; name: string }[] =>
  [...CLAUDE_MODELS, ...EARLIER.filter(([id]) => id === current)].map(([id, name]) => ({ id, name }));

/** Why this chat cannot move to a provider: it has started (it stays with its engine). A new chat in a folder may take Claude (S17) */
export type LockWhy = "started" | "folder" | "note" | "note_unlisted" | "note_history_unknown";

/** What a provider shows in place of models while it cannot list them */
export type SetupKind = "download" | "sign_in" | "failed" | "downloading" | "signing_in" | "checking" | "unsupported";

export type ProviderView = {
  id: ProviderId;
  name: string;
  /** "needs": the provider is not ready to start a chat (a dot on its icon); picking its models is not possible yet */
  status: "ready" | "needs";
  /** This chat cannot move to it (aria-disabled); `lock` of the result says why */
  locked: boolean;
  /** null: the menu draws the models Codex listed (`view.models`); else the models of this provider */
  models: { id: string; name: string; description: string | null }[] | null;
  /** The model this chat has on this provider (models only): the menu marks it. null: none */
  selected: string | null;
  /** A model was picked (models only): the chat becomes this provider's, or (a new Claude chat) takes this model. null: not for this provider (Codex has `onChoose`) */
  choose: ((modelId: string) => void) | null;
  /** Back to this provider: the chat is an empty Claude chat and this is Codex (its mark moves the chat at once). null: not now */
  switchTo: (() => void) | null;
  /** The one row shown instead of models; `act` null: it only reads */
  setup: { kind: SetupKind; act: (() => void) | null } | null;
  /** The chat is moving to it: nothing can be picked until it is done */
  disabled: boolean;
  /** The menu opened: ask for the provider's state again */
  onOpen?: () => void;
  /** Changes when the state changes while the menu is open: focus moves to the first row again */
  focusKey?: string | null;
};

/** What the menu shows: `lock` is the first reason a provider is locked, for one line under the list */
export type Providers = {
  list: ProviderView[];
  current: ProviderId;
  lock: { why: LockWhy; provider: ProviderId; note: string | null } | null;
  /** S18 L4: a chat with talk in it can move to Claude from this menu: "now" says it moves from the next message, "wait" that
   *  it waits for the reply that is coming */
  switching: "now" | "wait" | null;
  /** Another provider can be picked in this chat now: the menu is worth opening even with no Codex list */
  canSwitch: boolean;
};

export type ProvidersInput = {
  /** The app can run Claude (the Mac app; not the browser build) */
  allowClaude: boolean;
  /** A saved chat is opening or open */
  opening: boolean;
  /** Turns the chat has */
  turns: number;
  /** The chat has a folder */
  folder: boolean;
  /** The chat is a Claude chat already (a chat the user moved to Claude, or a saved Claude chat) */
  claude: boolean;
  /** The name the screen shows for the Claude chat's model (null: not a Claude chat, or not known yet) */
  claudeModel?: string | null;
  /** S37: the earlier model this chat was on and has not yet sent a message without: its row stays, to go back to */
  claudeOlder?: string | null;
  phase: Phase;
  /** A message was sent while starting and waits to go to Codex */
  pending?: boolean;
  claudeStatus: ClaudeStatus | null;
  /** The chat is being moved (a folder or a provider): nothing can be picked meanwhile */
  refolding: boolean;
  /** S18 L4: what Rust says about moving this chat to Claude (`chat_engine_options`); null: not asked yet */
  switchInfo?: SwitchOptions | null;
  /** A chat with talk in it takes Claude (Rust moves it; no new chat) */
  onSwitchClaude?: (modelId: string, name: string) => void;
  /** The menu opened on a Codex chat: ask Rust again whether it can move */
  onOpenCodex?: () => void;
  names: Record<ProviderId, string>;
  onChooseClaude: (modelId: string, name: string) => void;
  /** An empty Claude chat goes back to Codex (a new Codex chat in the same pane) */
  onChooseCodex?: () => void;
  onDownloadClaude: () => void;
  onSignInClaude: () => void;
  onOpenClaude?: () => void;
};

/** Claude's state as the one row that shows instead of its models (null: it is ready, models are shown) */
export function claudeSetup(status: ClaudeStatus | null): SetupKind | null {
  switch (status) {
    case "ready": return null;
    case "not_downloaded": return "download";
    case "signed_out": return "sign_in";
    case "failed": return "failed";
    case "downloading": return "downloading";
    case "signing_in": return "signing_in";
    case "unsupported": return "unsupported";
    default: return "checking";
  }
}

type LockInput = Pick<ProvidersInput, "opening" | "turns" | "folder" | "claude" | "phase" | "pending" | "switchInfo">;

/** A Codex chat that has talk in it may move to Claude (S18 L4) when Rust says so. `opening` is the saved chat's name for
 *  as long as the pane shows it, so a saved chat counts from the moment it has opened (ready or answering). */
const moves = (i: LockInput): boolean => !i.claude && i.turns > 0 && (i.phase === "ready" || i.phase === "working");

/** Why this chat cannot move to `id`, or null when it can (or is on it already). "busy": nothing starting or running may be left.
 *  An empty Codex chat still starting (and not yet sent into) can switch to Claude right away; an empty Claude chat may go
 *  back to Codex once ready; once it has started it stays with Claude. */
export function lockReason(i: LockInput, id: ProviderId): LockWhy | "busy" | null {
  if (id === (i.claude ? "claude" : "codex")) return null;
  if (id === "claude" && moves(i)) {
    const o = i.switchInfo;
    if (!o) return "started";
    // Claude not set up is shown by the menu itself (download / sign in), as for a new chat
    if (o.claude || o.why === "claude_not_ready") return null;
    return o.why === "folder" || o.why === "note" || o.why === "note_unlisted" || o.why === "note_history_unknown" ? o.why : "started";
  }
  if (i.opening || i.turns > 0) return "started";
  if (id === "claude" && !i.claude && i.phase === "starting" && !i.pending) return null;
  if (i.phase !== "ready" && i.phase !== "start_error") return "busy";
  return null;
}

/** A chat takes Claude only while it is new: no turns, not a saved chat, nothing starting or running */
export const canMoveToClaude = (i: LockInput & Pick<ProvidersInput, "allowClaude">): boolean => i.allowClaude && lockReason(i, "claude") === null;

export function providersFor(i: ProvidersInput): Providers {
  const current: ProviderId = i.claude ? "claude" : "codex";
  const why = (id: ProviderId) => lockReason(i, id);
  const list: ProviderView[] = [];
  const codexWhy = why("codex");
  const back = i.claude && codexWhy === null ? i.onChooseCodex ?? null : null;
  list.push({ id: "codex", name: i.names.codex, status: "ready", locked: codexWhy !== null || (i.claude && back === null), models: null, selected: null, choose: null, switchTo: back, setup: null, disabled: i.refolding, onOpen: i.claude ? undefined : i.onOpenCodex });
  if (i.allowClaude) {
    const claudeWhy = why("claude");
    const kind = claudeSetup(i.claudeStatus);
    const act = kind === "download" || kind === "failed" ? i.onDownloadClaude : kind === "sign_in" ? i.onSignInClaude : null;
    list.push({
      id: "claude",
      name: i.names.claude,
      status: kind === null ? "ready" : "needs",
      locked: claudeWhy !== null,
      models: kind === null ? claudeModels(i.claude ? i.claudeOlder ?? claudeModelId(i.claudeModel) : null).map((m) => ({ ...m, description: T.model.note[m.id] ?? null })) : null,
      selected: i.claude ? claudeModelId(i.claudeModel) ?? null : null,
      // a Claude chat takes another Claude model while it is empty (same rule as going back to Codex); once it has
      // started, its model is the one it started with
      choose: kind === null && (!i.claude || codexWhy === null) ? (id) => (moves(i) ? i.onSwitchClaude ?? i.onChooseClaude : i.onChooseClaude)(id, claudeModelName(id) ?? id) : null,
      switchTo: null,
      setup: kind === null ? null : { kind, act },
      disabled: i.refolding,
      onOpen: i.onOpenClaude,
      focusKey: i.claudeStatus,
    });
  }
  const reasons = list.flatMap((p) => {
    const w = why(p.id);
    return w === "started" || w === "folder" || w === "note" || w === "note_unlisted" || w === "note_history_unknown" ? [{ why: w, provider: p.id, note: w === "note" ? i.switchInfo?.note ?? null : null }] : [];
  });
  return {
    list,
    current,
    lock: reasons.find((r) => r.why === "started") ?? reasons[0] ?? null,
    switching: moves(i) && why("claude") === null ? (i.phase === "working" ? "wait" : "now") : null,
    canSwitch: list.some((p) => p.id !== current && !p.locked),
  };
}
