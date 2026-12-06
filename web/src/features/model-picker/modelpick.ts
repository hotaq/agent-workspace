// S14: the model and thinking effort of a chat. Two values are never mixed up: the pick (what the chat sends with its
// next message; Rust checks it against the latest list and saves it per chat) and what the thread is using now
// (`thread/read`). With a list the picker shows the pick; without one it shows only what is in use, locked
// (docs/design/S14-model-picker/spec.md). Rust sends only what the list gave, so the screen never invents a model.
import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
import type { Api } from "../chat/chat.ts";

export type Effort = { effort: string; description: string | null };
/** Rust `ModelInfo` (`models_list`) */
export type Model = { id: string; name: string; description: string | null; defaultEffort: string | null; isDefault: boolean; efforts: Effort[] };
/** Rust `Pick` and `InUse`: a model id and its effort (none for a model with no efforts) */
export type Pick = { model: string; effort: string | null };
/** null: not answered yet; "failed": Codex gave no models */
export type ModelList = Model[] | "failed" | null;

/** Asked again, when the list has failed and the chat gets focus, after this long (spec "Retrying") */
export const RETRY_MS = 60_000;

/** "high" → "High" */
export const effortWord = (e: string) => (e === "" ? e : e[0].toUpperCase() + e.slice(1));

const text = (v: unknown, max = 300): string | null => (typeof v === "string" && v !== "" ? v.slice(0, max) : null);

/** What Rust sent, kept to what the screen reads; a malformed model is left out, never guessed */
export function readModels(raw: unknown): Model[] {
  const out: Model[] = [];
  for (const m of Array.isArray(raw) ? raw : []) {
    const id = text(m?.id, 100);
    if (id === null || out.some((x) => x.id === id)) continue;
    const efforts: Effort[] = [];
    for (const e of Array.isArray(m.efforts) ? m.efforts : []) {
      const effort = text(e?.effort, 100);
      if (effort !== null && !efforts.some((x) => x.effort === effort)) efforts.push({ effort, description: text(e.description) });
    }
    out.push({ id, name: text(m.name, 100) ?? id, description: text(m.description), defaultEffort: text(m.defaultEffort, 100), isDefault: m.isDefault === true, efforts });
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

export function pickView(list: ModelList, saved: Pick | null, inUse: Pick | null): PickView {
  if (Array.isArray(list)) {
    const s = shownPick(list, saved, inUse);
    if (s) return { kind: "live", models: list, ...s };
  }
  // no list (yet, or failed): never an unsent pick, only what is in use
  return inUse === null ? null : { kind: "locked", name: inUse.model, effort: inUse.effort, loading: list === null };
}

/** `list`, once for the whole window: Rust keeps one latest list for every chat, so the screen does too. A failed ask in
 *  one chat empties it for all, and no chat keeps showing a list that Rust no longer has (Tester, #107). */
const shared = { list: null as ModelList, askedAt: 0, seq: 0, subs: new Set<() => void>() };
const subscribe = (f: () => void) => {
  shared.subs.add(f);
  return () => void shared.subs.delete(f);
};
const setShared = (list: ModelList) => {
  shared.list = list;
  shared.subs.forEach((f) => f());
};
/** For tests: forget the list */
export function resetModelList() {
  shared.list = null;
  shared.askedAt = 0;
  shared.seq++;
}

/** Asks Rust for the list; an answer of an older ask than the latest is dropped */
function askModels(api: Api) {
  const mine = ++shared.seq;
  shared.askedAt = Date.now();
  api.invoke<{ models?: unknown } | null>("models_list").then(
    (r) => {
      if (mine !== shared.seq) return;
      const models = readModels(r?.models);
      setShared(models.length > 0 ? models : "failed");
    },
    () => {
      if (mine === shared.seq) setShared("failed");
    },
  );
}

/**
 * The chat's model state. `live`: the chat is open (ready or working), when the list and the chat's values are asked;
 * `running`: a turn runs (what the thread uses is asked again when it ends); `active`: the chat is on screen (a failed
 * list is asked again after a minute); `folder`: when it changes (a new chat in another folder) the chat's values are
 * forgotten and asked again. There is no picker until the chat's own values have answered: a default shown before
 * that could be taken for the chat's pick. Replies after a newer ask or a newer pick are dropped.
 */
export function useModelPick(api: Api, live: boolean, running: boolean, active: boolean, folder: string | null = null) {
  const list = useSyncExternalStore(subscribe, () => shared.list);
  const [saved, setSaved] = useState<Pick | null>(null);
  const [inUse, setInUse] = useState<Pick | null>(null);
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

  const askList = useCallback(() => askModels(api), [api]);

  const askChat = useCallback(() => {
    const mine = ++chatSeq.current;
    const epoch = pickEpoch.current;
    api.invoke<{ pick?: unknown; inUse?: unknown } | null>("chat_model").then(
      (r) => {
        if (gone.current || mine !== chatSeq.current) return;
        if (!runningNow.current) setInUse(readPick(r?.inUse)); // while a turn runs the thread's own answer is not asked for (it is when the turn ends)
        if (epoch === pickEpoch.current) setSaved(readPick(r?.pick)); // a pick made since is newer than this answer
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
    if (was.running && !running && !Array.isArray(shared.list)) askList();
  }, [live, running, listKey, askChat, askList]);
  // another folder is another chat (Rust made a new one): what the old one had is not this one's
  const folderSeen = useRef(folder);
  useEffect(() => {
    if (folderSeen.current === folder) return;
    folderSeen.current = folder;
    pickEpoch.current++;
    setSaved(null);
    setInUse(null);
    setKnown(false);
    if (live) askChat();
  }, [folder]); // eslint-disable-line react-hooks/exhaustive-deps -- only when the folder changes
  useEffect(() => {
    if (active && live && !Array.isArray(list) && Date.now() - shared.askedAt >= RETRY_MS) askList();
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
    if (!Array.isArray(shared.list)) askList();
  }, [askList]);

  return { view: known ? pickView(fresh ? list : Array.isArray(list) ? null : list, saved, inUse) : null, choose, retry };
}
