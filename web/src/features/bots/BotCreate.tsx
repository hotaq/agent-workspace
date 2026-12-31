// The New bot page (S33 PR 6b): holds the draft, asks `bot_create`. Rust checks everything again and has the last word.
import { type ReactNode, useEffect, useRef, useState } from "react";
import { DRAG } from "../../app/titlebar.ts";
import { B } from "../../copy/bots.ts";
import type { Api, ErrorPayload } from "../chat/chat.ts";
import { LIST_CMD, type Model, readModels } from "../model-picker/modelpick.ts";
import { claudeModels } from "../model-picker/providers.ts";
import type { BotColour } from "./BotAvatar.tsx";
import { BackButton } from "./BotsLook.tsx";
import { type Bot, MAX_BOTS } from "./listing.ts";
import { type BotDraft, type BotErrorKind, type BotErrors, chars, INSTRUCTIONS_MAX, NewBot, nextColour } from "./NewBot.tsx";

export const NAME_MAX = 40;
export const ROLE_MAX = 24;
/** Claude's model when a bot names none (Rust's `DEFAULT_MODEL`) */
export const CLAUDE_DEFAULT = "claude-sonnet-5-6";

export const CLOSE = <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M5 5l8 8M13 5l-8 8" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" /></svg>;

/** What Rust refused, as the field's own word; anything else is the form's "could not save" */
export function refusal(e: ErrorPayload | undefined): BotErrors {
  const field = e?.why;
  if (field === "name" || field === "role" || field === "instructions") {
    const what = e?.kind === "bot_too_long" ? "long" : e?.kind === "secret_detected" ? "secret" : e?.kind === "bot_empty" ? "empty" : null;
    const kind = what && `${field}_${what}`;
    if (kind && kind in B.create.error) return { [field]: kind as BotErrorKind };
  }
  return { form: "failed" };
}

export function BotCreate({ api, used, count, narrow, toolbar, behind, onCreated, onClose }: {
  api: Api; used: BotColour[]; count: number; narrow: boolean; toolbar?: ReactNode; behind: boolean;
  onCreated: (bot: Bot) => void; onClose: (showRing: boolean) => void;
}) {
  const [draft, setDraft] = useState<BotDraft>(() => ({ name: "", role: "General", colour: nextColour(used), instructions: "", engine: "codex", model: "", effort: null }));
  const [refused, setRefused] = useState<BotErrors>({});
  const [tooMany, setTooMany] = useState(false);
  const [busy, setBusy] = useState(false);
  const [codex, setCodex] = useState<Model[]>([]);
  const [claude, setClaude] = useState<Model[]>([]);
  const root = useRef<HTMLElement>(null);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    root.current?.querySelector<HTMLInputElement>("input.field")?.focus();
    return () => void (mounted.current = false);
  }, []);
  // each engine's list, asked when it is first shown; none: Codex offers "Last used model", Claude its fixed names
  useEffect(() => {
    const set = draft.engine === "codex" ? setCodex : setClaude;
    api.invoke<{ models?: unknown } | null>(LIST_CMD[draft.engine]).then(
      (r) => mounted.current && set(readModels(r?.models, draft.engine)),
      () => {},
    );
  }, [api, draft.engine]);

  const listed = draft.engine === "codex" ? codex : claude;
  // Rust also lists the earlier Claude models, for the chats that are on them; a new bot is not offered those (S37)
  const models = draft.engine === "claude" ? claudeModels(null) : listed;
  const efforts = listed.find((m) => m.id === draft.model)?.efforts.map((e) => e.effort) ?? [];
  const full = tooMany || count >= MAX_BOTS;

  const errors: BotErrors = {
    ...refused,
    ...(chars(draft.name.trim()) > NAME_MAX && { name: "name_long" as const }),
    ...(chars(draft.role.trim()) > ROLE_MAX && { role: "role_long" as const }),
    ...(chars(draft.instructions) > INSTRUCTIONS_MAX && { instructions: "instructions_long" as const }),
  };
  const canSubmit = draft.name.trim() !== "" && !errors.name && !errors.role && !errors.instructions && !full;

  const submit = () => {
    if (!canSubmit || busy) return;
    setBusy(true);
    setRefused({});
    const { colour, effort, ...rest } = draft;
    api.invoke<Bot>("bot_create", { ...rest, color: colour, ...(effort && { effort }) }).then(
      (bot) => mounted.current && onCreated(bot),
      (e: ErrorPayload) => {
        if (!mounted.current) return;
        setBusy(false);
        if (e?.kind === "bot_too_many") setTooMany(true);
        else setRefused(refusal(e));
      },
    );
  };

  return (
    <section ref={root} className="pane mem settings" inert={behind || undefined} aria-label={B.newBot} onKeyDown={(e) => {
      // the Role list answers its own Esc first
      if (e.key !== "Escape" || e.defaultPrevented || e.nativeEvent.isComposing) return;
      e.stopPropagation();
      onClose(true);
    }}>
      <header {...DRAG}>
        {toolbar}
        {narrow && <BackButton onBack={() => onClose(false)} />}
        <span className="chat-name">{B.newBot}</span>
        {!narrow && <button type="button" className="icon memory-close" aria-label={B.create.close} onClick={(e) => onClose(e.detail === 0)}>{CLOSE}</button>}
      </header>
      <main>
        <div className="col">
          <NewBot draft={draft} errors={errors} models={models} efforts={efforts} lastModel={draft.engine === "codex"} canSubmit={canSubmit} busy={busy} full={full ? MAX_BOTS : undefined}
            onSubmit={submit} onCancel={() => onClose(false)}
            onChange={(change) => {
              setRefused({});
              setDraft((d) => ({
                ...d, ...change,
                // a model belongs to its engine, a level to its model
                ...(change.engine && change.engine !== d.engine && { model: change.engine === "claude" ? CLAUDE_DEFAULT : "", effort: null }),
                ...(change.model !== undefined && change.model !== d.model && { effort: null }),
              }));
            }} />
        </div>
      </main>
    </section>
  );
}
