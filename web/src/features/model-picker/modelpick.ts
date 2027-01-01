// S14: the model and thinking effort of a chat. Two values are never mixed up: the pick (what the chat sends with its
// next message; Rust checks it against the latest list and saves it per chat) and what the thread is using now
// (`thread/read`). With a list the picker shows the pick; without one it shows only what is in use, locked
// (docs/design/S14-model-picker/spec.md). Rust sends only what the list gave, so the screen never invents a model.
import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
import type { Api } from "../chat/chat.ts";
import { T } from "../../copy/strings.ts";
import { claudeModelName } from "./providers.ts";

export type Effort = { effort: string; description: string | null };
/** Rust `ModelInfo` (`models_list`) */
export type Model = { id: string; name: string; description: string | null; defaultEffort: string | null; isDefault: boolean; efforts: Effort[] };
/** Rust `Pick` and `InUse`: a model id and its effort (none for a model with no efforts) */
export type Pick = { model: string; effort: string | null };
/** null: not answered yet; "failed": Codex gave no models */
export type ModelList = Model[] | "failed" | null;

/** Asked again, when the list has failed and the chat gets focus, after this long (spec "Retrying") */
export const RETRY_MS = 60_000;

/** The words for the levels Codex and Claude have (S23, UX/UI copy); a level not here keeps its own spelling, capitalised */
const WORDS: Record<string, string> = { low: "Low", medium: "Medium", high: "High", xhigh: "Extra high", max: "Max" };
export const effortWord = (e: string) => WORDS[e] ?? (e === "" ? e : e[0].toUpperCase() + e.slice(1));

/** Which engine's models: each has its own list and its own Rust command (S23) */
export type Engine = "codex" | "claude";
export const LIST_CMD: Record<Engine, string> = { codex: "models_list", claude: "claude_models_list" };

const text = (v: unknown, max = 300): string | null => (typeof v === "string" && v !== "" ? v.slice(0, max) : null);

/** What Rust sent, kept to what the screen reads; a malformed model is left out, never guessed */
export function readModels(raw: unknown, engine: Engine = "codex"): Model[] {
  const out: Model[] = [];
  for (const m of Array.isArray(raw) ? raw : []) {
    const id = text(m?.id, 100);
    if (id === null || out.some((x) => x.id === id)) continue;
    const efforts: Effort[] = [];
    for (const e of Array.isArray(m.efforts) ? m.efforts : []) {
      const effort = text(e?.effort, 100);
      // Claude's levels come with no text from Rust: the one-line words are the screen's (S23)
      if (effort !== null && !efforts.some((x) => x.effort === effort)) efforts.push({ effort, description: text(e.description) ?? (engine === "claude" ? T.model.effortHint[effort] ?? null : null) });
    }
    // the Claude names are the ones the rest of the screen uses (the model rows, the chat's pill)
    out.push({ id, name: (engine === "claude" ? claudeModelName(id) : null) ?? text(m.name, 100) ?? id, description: text(m.description), defaultEffort: text(m.defaultEffort, 100), isDefault: m.isDefault === true, efforts });
  }
  return out;
}

export function readPick(raw: unknown): Pick | null {
  const r = raw as { model?: unknown; effort?: unknown } | null;
  const model = text(r?.model, 100);
  return model === null ? null : { model, effort: text(r?.effort, 100) };
}

/** Where a model starts: its default effort, else its first; none for a model with no efforts */
export const startEffort = (m: Model): string | null =>
  m.efforts.length === 0 ? null : m.efforts.some((e) => e.effort === m.defaultEffort) ? m.defaultEffort : m.efforts[0].effort;

/** The effort a model takes when it is picked: the current one if the model has it, else its own start (spec "Choosing") */
export const effortFor = (m: Model, current: string | null): string | null =>
  m.efforts.some((e) => e.effort === current) ? current : startEffort(m);

const find = (list: Model[], id: string) => list.find((m) => m.id === id);

/** The pick shown with a list: the saved one if the list has it; else what the thread uses, if the list knows that;
 *  else the list's default (Codex's own default for a thread that has nothing yet) */
export function shownPick(list: Model[], saved: Pick | null, inUse: Pick | null): { model: Model; effort: string | null } | null {
  const m = saved && find(list, saved.model);
  if (saved && m && (saved.effort === null ? m.efforts.length === 0 : m.efforts.some((e) => e.effort === saved.effort))) return { model: m, effort: saved.effort };
  const u = inUse && find(list, inUse.model);
  if (inUse && u) return { model: u, effort: effortFor(u, inUse.effort) };
  const d = list.find((x) => x.isDefault) ?? list[0];
  return d ? { model: d, effort: startEffort(d) } : null;
}

/** What the picker draws: nothing, a live picker, or only what the thread runs on, locked */
export type PickView =
  | null
  | { kind: "live"; models: Model[]; model: Model; effort: string | null }
  | { kind: "locked"; name: string; effort: string | null; loading: boolean };

export function pickView(list: ModelList, saved: Pick | null, inUse: Pick | null, engine: Engine = "codex"): PickView {
  // S37: a Claude chat is on one model; when the list lacks it, no other model may show as the chat's
  if (Array.isArray(list) && !(engine === "claude" && inUse && !find(list, inUse.model))) {
    const s = shownPick(list, saved, inUse);
    if (s) return { kind: "live", models: list, ...s };
  }
  // no list (yet, or failed): never an unsent pick, only what is in use
  return inUse === null ? null : { kind: "locked", name: inUse.model, effort: inUse.effort, loading: list === null };
}

/** `list`, once for the whole window: Rust keeps one latest list for every chat, so the screen does too. A failed ask in
 *  one chat empties it for all, and no chat keeps showing a list that Rust no longer has (Tester, #107). Each engine has its own. */
const store = () => ({ list: null as ModelList, askedAt: 0, seq: 0, subs: new Set<() => void>() });
const shared: Record<Engine, ReturnType<typeof store>> = { codex: store(), claude: store() };
const setShared = (engine: Engine, list: ModelList) => {
  shared[engine].list = list;
  shared[engine].subs.forEach((f) => f());
};
/** For tests: forget the lists */
export function resetModelList() {
  for (const s of Object.values(shared)) {
    s.list = null;
    s.askedAt = 0;
    s.seq++;
  }
}

/** Asks Rust for the list; an answer of an older ask than the latest is dropped */
function askModels(api: Api, engine: Engine) {
  const s = shared[engine];
  const mine = ++s.seq;
  s.askedAt = Date.now();
  api.invoke<{ models?: unknown } | null>(LIST_CMD[engine]).then(
    (r) => {
      if (mine !== s.seq) return;
      const models = readModels(r?.models, engine);
      setShared(engine, models.length > 0 ? models : "failed");
    },
    () => {
      if (mine === s.seq) setShared(engine, "failed");
    },
  );
}

/**
 * The chat's model state. `live`: the chat is open (ready or working), when the list and the chat's values are asked;
 * `running`: a turn runs (what the thread uses is asked again when it ends); `active`: the chat is on screen (a failed
 * list is asked again after a minute); `folder`: when it changes (a new chat in another folder) the chat's values are
 * forgotten and asked again; so are they when `engine` or the Claude chat's `model` changes (S23: a Claude chat has its
 * own list and its own Rust command). There is no picker until the chat's own values have answered: a default shown before
 * that could be taken for the chat's pick. Replies after a newer ask or a newer pick are dropped.
 */
export function useModelPick(api: Api, live: boolean, running: boolean, active: boolean, folder: string | null = null, engine: Engine = "codex", model: string | null = null) {
  const sh = shared[engine];
  const subscribe = useCallback((f: () => void) => {
    sh.subs.add(f);
    return () => void sh.subs.delete(f);
  }, [sh]);
  const list = useSyncExternalStore(subscribe, () => sh.list);
  const [saved, setSaved] = useState<Pick | null>(null);
  const [inUse, setInUse] = useState<Pick | null>(null);
  /** S33: a bot chat whose model is not the one its bot names, and why (Rust `chat_model` `bot`) */
  const [bot, setBot] = useState<{ wanted: string; why: string } | null>(null);
  /** the chat has said what it has (its pick and what it uses), even if that is nothing */
  const [known, setKnown] = useState(false);
  /** the chat's values were asked after the latest list came: until then a list is not trusted for this chat (what the label
   *  says must be what the next message sends; Tester, #107 round 2) */
  const [fresh, setFresh] = useState(false);
  const runningNow = useRef(running);
  runningNow.current = running;
  const chatSeq = useRef(0);
  const pickEpoch = useRef(0);
  const gone = useRef(false);
  useEffect(() => {
    gone.current = false;
    return () => {
      gone.current = true;
    };
  }, []);

  const askList = useCallback(() => askModels(api, engine), [api, engine]);

  const askChat = useCallback(() => {
    const mine = ++chatSeq.current;
    const epoch = pickEpoch.current;
    api.invoke<{ pick?: unknown; inUse?: unknown; bot?: { wanted?: unknown; why?: unknown } } | null>("chat_model").then(
      (r) => {
        if (gone.current || mine !== chatSeq.current) return;
        if (!runningNow.current) setInUse(readPick(r?.inUse)); // while a turn runs the thread's own answer is not asked for (it is when the turn ends)
        if (epoch === pickEpoch.current) setSaved(readPick(r?.pick)); // a pick made since is newer than this answer
        setBot(typeof r?.bot?.wanted === "string" && typeof r.bot.why === "string" ? { wanted: r.bot.wanted, why: r.bot.why } : null);
        setKnown(true);
        setFresh(true);
      },
      () => {
        // the chat isn't open now: it has nothing to say
        if (!gone.current && mine === chatSeq.current) {
          setKnown(true);
          setFresh(true);
        }
      },
    );
  }, [api]);

  const listKey = Array.isArray(list) ? "list" : list;
  useEffect(() => {
    if (live) askList();
  }, [live, askList]);
  const seen = useRef({ key: listKey, running });
  useEffect(() => {
    const was = seen.current;
    seen.current = { key: listKey, running };
    const listChanged = was.key !== listKey;
    if (listChanged && listKey === "list") setFresh(false); // a list came back: this chat's values are asked again before it is trusted
    if (!live) return;
    if (!running || listChanged) askChat();
    // a turn ended and there is still no list (Codex may have started again under it): ask for it again
    if (was.running && !running && !Array.isArray(sh.list)) askList();
  }, [live, running, listKey, askChat, askList]);
  // another folder is another chat (Rust made a new one), and so is another engine or Claude model: what the old one had is not this one's
  const folderSeen = useRef(`${folder}\0${engine}\0${model}`);
  useEffect(() => {
    const now = `${folder}\0${engine}\0${model}`;
    if (folderSeen.current === now) return;
    folderSeen.current = now;
    pickEpoch.current++;
    setSaved(null);
    setInUse(null);
    setBot(null);
    setKnown(false);
    setFresh(false);
    if (live) askChat();
  }, [folder, engine, model]); // eslint-disable-line react-hooks/exhaustive-deps -- only when the chat changes
  useEffect(() => {
    if (active && live && !Array.isArray(list) && Date.now() - sh.askedAt >= RETRY_MS) askList();
  }, [active]); // eslint-disable-line react-hooks/exhaustive-deps -- only when the chat gets focus

  const choose = useCallback(
    (model: Model, effort: string | null) => {
      const epoch = ++pickEpoch.current;
      setSaved({ model: model.id, effort });
      api.invoke<unknown>("chat_model_set", { model: model.id, effort }).then(
        (r) => {
          const got = readPick(r);
          if (!gone.current && epoch === pickEpoch.current && got) setSaved(got);
        },
        () => {
          // the list changed under us (bad_model), or the chat went away: ask again, show what Rust has
          if (gone.current || epoch !== pickEpoch.current) return;
          askList();
          askChat();
        },
      );
    },
    [api, askList, askChat],
  );

  /** Codex started again (a folder chat): a list that failed is asked again */
  const retry = useCallback(() => {
    if (!Array.isArray(sh.list)) askList();
  }, [askList, sh]);

  // S37: a Claude chat knows its own model: it stands in when Rust's answer is missing, never the list's default
  const used = inUse ?? (engine === "claude" && model ? { model, effort: null } : null);
  return { view: known ? pickView(fresh ? list : Array.isArray(list) ? null : list, saved, used, engine) : null, choose, retry, bot, inUse, models: Array.isArray(list) ? list : null };
}
