// The chat screen (spec.md, direction "1 เธรด"). The state machine is in docs/stories/S4-chat-screen.md.
// Codex text is always rendered as React text, never as HTML.
import { memo, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { type Answer, type Api, type ErrorPayload, type PiecePayload, MAX_TEXT_BYTES, PIECE, byteLength, copyText, errorCopy, paragraphs, restartingText, startingText, waitingText } from "./chat.ts";

type Phase = "starting" | "start_error" | "ready" | "working";
type TurnState = "waiting" | "stream" | "done" | "stopped" | "error";
export type Turn = {
  id: number;
  you: string;
  /** The answer so far; a new `item` starts a new paragraph */
  text: string;
  item: string | null;
  state: TurnState;
  /** Error kind, when `state` is "error" */
  kind?: string;
  /** The error's action was used (it shows once) */
  used?: boolean;
  sentAt: number;
  /** Codex was started again just before this turn (it forgets earlier turns) */
  restarted?: boolean;
};

/** Follow mode is on within this distance of the end (spec 6) */
const FOLLOW_PX = 48;
/** Height of the stuck question bar before it was ever measured (one line, app.css .ask) */
const ASK_PX = 34;

const STATUS: Record<Phase, string> = { starting: "กำลังเปิด", start_error: "เปิดไม่ได้", ready: "พร้อม", working: "กำลังทำงาน" };

export function App({ api }: { api: Api }) {
  const [phase, setPhaseState] = useState<Phase>("starting");
  const [startKind, setStartKind] = useState("internal");
  const [turns, setTurns] = useState<Turn[]>([]);
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [follow, setFollow] = useState(true);
  const [now, setNow] = useState(() => Date.now());
  const [startedAt, setStartedAt] = useState(() => Date.now());
  /** The turn whose question scrolled out of view above the text you read (it sticks under the header) */
  const [reading, setReading] = useState<number | null>(null);

  // Refs hold what event handlers must read right away (before React renders again)
  const phaseRef = useRef<Phase>("starting");
  const currentRef = useRef<number | null>(null); // the running turn
  const nextId = useRef(0);
  const stopping = useRef(false);
  const starting = useRef(false);
  const closing = useRef(false);
  const lastEnded = useRef(0); // Rust turn number of the last chat_send that ended: its late pieces (and older) are dropped
  const gotPiece = useRef(false); // the running turn has shown text
  const resendAfterStart = useRef<string | null>(null);
  const retryText = useRef<string | null>(null); // the running turn's text, when an error's "send again" sent it
  const followRef = useRef(true);
  const box = useRef<HTMLTextAreaElement>(null);
  const main = useRef<HTMLElement>(null);
  const startAction = useRef<HTMLButtonElement>(null);
  const askHeight = useRef(ASK_PX);

  const setPhase = (p: Phase) => {
    phaseRef.current = p;
    setPhaseState(p);
  };

  const start = () => {
    if (starting.current) return;
    starting.current = true;
    setPhase("starting");
    setStartedAt(Date.now());
    setNow(Date.now());
    api.invoke("chat_start").then(
      () => {
        setPhase("ready");
        const again = resendAfterStart.current;
        resendAfterStart.current = null;
        if (again !== null) send(again, false, true);
      },
      (e: ErrorPayload) => {
        resendAfterStart.current = null;
        if (closing.current) return;
        setStartKind(e?.kind ?? "internal");
        setPhase("start_error");
      },
    ).finally(() => (starting.current = false));
  };

  const finish = (id: number, outcome: { full: string } | { error: ErrorPayload }, turn: number | undefined) => {
    if (turn !== undefined) lastEnded.current = Math.max(lastEnded.current, turn);
    if (currentRef.current !== id) return;
    currentRef.current = null;
    const stopAsked = stopping.current;
    stopping.current = false;
    const update = (change: (t: Turn) => Turn | null) =>
      setTurns((ts) => ts.flatMap((t) => (t.id !== id ? [t] : (change(t) ?? []))));
    if ("full" in outcome) {
      update((t) => ({ ...t, state: "done", text: t.text === outcome.full ? t.text : outcome.full }));
    } else {
      const kind = outcome.error?.kind ?? "internal";
      if (kind === "closed" && closing.current) return; // we closed it ourselves
      if (kind === "closed" && retryText.current !== null && !stopAsked && !gotPiece.current) {
        // "Send again" after a timeout, but Rust had closed Codex: start it again, then send the same text once.
        // Not after Stop, not once text came (the turn ends as usual), and the send after the start is a plain one.
        resendAfterStart.current = retryText.current;
        retryText.current = null;
        update(() => null);
        setPhase("ready");
        start();
        return;
      }
      if (kind === "stopped") update((t) => ({ ...t, state: "stopped" }));
      else if (kind === "busy") {
        let back = "";
        update((t) => ((back = t.you), null));
        setText((cur) => (cur === "" ? back : `${back}\n${cur}`));
        setBusy(true);
      } else {
        if (kind === "text_too_long") update((t) => (setText((cur) => (cur === "" ? t.you : cur)), t));
        update((t) => ({ ...t, state: "error", kind }));
      }
    }
    setPhase("ready");
  };

  const send = (message: string, retry = false, restarted = false) => {
    if (phaseRef.current !== "ready" || message.trim() === "" || byteLength(message) > MAX_TEXT_BYTES) return false;
    const id = ++nextId.current;
    currentRef.current = id;
    stopping.current = false;
    setPhase("working");
    setBusy(false);
    gotPiece.current = false;
    retryText.current = retry ? message : null;
    setTurns((ts) => [...ts, { id, you: message, text: "", item: null, state: "waiting", sentAt: Date.now(), restarted }]);
    setNow(Date.now());
    followRef.current = true;
    setFollow(true);
    if (document.activeElement !== box.current) box.current?.focus(); // never left on Stop (spec 7)
    api.invoke<Answer>("chat_send", { text: message }).then(
      (answer) => finish(id, { full: answer.text }, answer.turn),
      (error: ErrorPayload) => finish(id, { error }, error?.turn),
    );
    return true;
  };

  const stop = () => {
    if (phaseRef.current !== "working" || stopping.current) return; // one chat_stop per turn
    stopping.current = true;
    api.invoke("chat_stop").catch(() => {});
  };

  const onPiece = (p: PiecePayload) => {
    const id = currentRef.current;
    if (id === null || p.turn <= lastEnded.current) return; // late pieces after their turn ended
    gotPiece.current = true;
    setTurns((ts) =>
      ts.map((t) => {
        if (t.id !== id || (t.state !== "waiting" && t.state !== "stream")) return t;
        const gap = t.item !== null && t.item !== p.item && t.text !== "" ? "\n\n" : "";
        return { ...t, state: "stream", item: p.item, text: t.text + gap + p.text };
      }),
    );
  };

  // The handlers above change with each render; the listeners below call the latest one
  const latest = useRef({ onPiece, start, stop, pin: () => {} });
  latest.current = { onPiece, start, stop, pin: () => {} };

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let gone = false;
    const begin = () => !gone && latest.current.start();
    api.listen<PiecePayload>(PIECE, (e) => latest.current.onPiece(e.payload)).then(
      (off) => (gone ? off() : ((unlisten = off), begin())),
      begin, // without pieces the answer still shows when the turn ends
    );
    const onHide = () => {
      closing.current = true;
      api.invoke("chat_close").catch(() => {});
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && phaseRef.current === "working") {
        e.preventDefault();
        latest.current.stop();
      }
    };
    window.addEventListener("pagehide", onHide);
    window.addEventListener("keydown", onKey);
    return () => {
      gone = true;
      unlisten?.();
      window.removeEventListener("pagehide", onHide);
      window.removeEventListener("keydown", onKey);
    };
  }, [api]);

  // Focus moves (spec 7)
  const prevPhase = useRef<Phase>("starting");
  useEffect(() => {
    const before = prevPhase.current;
    prevPhase.current = phase;
    if (phase === "start_error") startAction.current?.focus();
    else if (phase === "ready" && before === "starting") box.current?.focus();
    else if (phase === "ready" && before === "working") {
      const at = document.activeElement;
      if (!at || at === document.body) box.current?.focus(); // it was on Stop, which is gone now
    }
  }, [phase]);

  // The waiting line and the starting line count seconds
  const counting = phase === "starting" || turns.some((t) => t.state === "waiting");
  useEffect(() => {
    if (!counting) return;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [counting]);

  // The turn you read: the last one whose question starts above the top of the view.
  // Its question sticks under the header only while all of the question is out of view, its answer goes on below
  // the bar (so the next question is never under it), and no button (copy, an error's action) is under it.
  const findReading = () => {
    const m = main.current;
    if (!m) return;
    const bar = m.parentElement?.querySelector(".ask")?.getBoundingClientRect().height;
    if (bar) askHeight.current = bar;
    const top = m.getBoundingClientRect().top;
    const under = top + askHeight.current;
    let id: number | null = null;
    for (const q of m.querySelectorAll<HTMLElement>(".you[data-turn]")) {
      const r = q.getBoundingClientRect();
      if (r.top >= top) break;
      const answer = q.nextElementSibling;
      const covers = (e: Element) => {
        const b = e.getBoundingClientRect();
        return b.bottom > top && b.top < under;
      };
      const free = !!answer && answer.getBoundingClientRect().bottom > under && ![...m.querySelectorAll("button")].some(covers);
      id = r.bottom <= top && free ? Number(q.dataset.turn) : null;
    }
    setReading(id);
  };

  // Follow mode: pinned to the bottom while on; never pulls you down once you scrolled up (spec 6).
  // New text, a resized window and a taller text box all keep the bottom in view.
  const pin = () => {
    const m = main.current;
    if (m && followRef.current) m.scrollTop = m.scrollHeight;
    findReading();
  };
  latest.current.pin = pin;
  useLayoutEffect(pin, [turns]);
  useEffect(() => {
    const onResize = () => latest.current.pin();
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);
  const onScroll = () => {
    const m = main.current!;
    const near = m.scrollHeight - m.scrollTop - m.clientHeight <= FOLLOW_PX;
    followRef.current = near;
    setFollow(near);
    findReading();
  };
  const jump = () => {
    const m = main.current!;
    followRef.current = true;
    setFollow(true);
    m.scrollTop = m.scrollHeight;
  };

  // The text box grows with its text up to its max height, then scrolls
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    el.style.height = "auto";
    const max = parseFloat(getComputedStyle(el).maxHeight) || Infinity;
    el.style.height = `${Math.min(el.scrollHeight, max)}px`;
    el.style.overflowY = el.scrollHeight > max ? "auto" : "hidden";
    pin();
  }, [text]);

  const act = useCallback((t: Turn) => {
    if (t.used || phaseRef.current !== "ready") return;
    const action = errorCopy(t.kind ?? "internal").action;
    if (action === "none") return;
    setTurns((ts) => ts.map((x) => (x.id === t.id ? { ...x, used: true } : x)));
    if (action === "start") latest.current.start();
    else send(t.you, true); // eslint-disable-line -- send reads refs only
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  const working = phase === "working";
  const canType = phase === "ready" || working;
  const tooLong = byteLength(text) > MAX_TEXT_BYTES;
  const canSend = phase === "ready" && text.trim() !== "" && !tooLong;
  const sendFromBox = () => {
    if (canSend && send(text)) setText("");
  };
  const onKeyDown = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key !== "Enter" || e.shiftKey) return;
    if (e.nativeEvent.isComposing || e.keyCode === 229) return; // Enter that confirms Thai IME text
    e.preventDefault();
    sendFromBox();
  };

  const startError = phase === "start_error" && (
    <ErrorBox kind={startKind} canAct onAct={() => latest.current.start()} actionRef={startAction} />
  );
  const blank = turns.length === 0;
  const asked = reading === null ? undefined : turns.find((t) => t.id === reading);

  return (
    <>
      <header>
        <h1>agent-workspace</h1>
        <p className="status label" role="status" data-phase={phase}>Codex · {STATUS[phase]}</p>
        {asked && <div className="ask" aria-hidden="true"><p>{asked.you}</p></div>}
      </header>
      <main ref={main} onScroll={onScroll}>
        {blank ? (
          <div className="col blank">
            {phase === "starting" && (
              <>
                <h2>กำลังเปิด Codex</h2>
                <p>{startingText(now - startedAt)}</p>
              </>
            )}
            {(phase === "ready" || working) && (
              <>
                <h2>ถาม Codex ได้เลย</h2>
                <p>Codex ตอบเป็นข้อความเท่านั้น ยังรันคำสั่งหรือแก้ไฟล์ในเครื่องไม่ได้</p>
                <p>แชตนี้ไม่ถูกบันทึก ปิดแอปแล้วจะหายไป · ข้อความแรกอาจรอนานกว่าปกติ</p>
              </>
            )}
            {startError}
          </div>
        ) : (
          <div className="col">
            {turns.map((t) => (
              <TurnView key={t.id} turn={t} now={t.state === "waiting" ? now : 0} canAct={t.state === "error" && phase === "ready"} onAct={act} />
            ))}
            {phase === "starting" && <p className="after starting">{restartingText(now - startedAt)}</p>}
            {startError}
          </div>
        )}
      </main>
      <footer>
        {working && !follow && (
          <div className="jump-wrap">
            <button className="jump" type="button" onClick={jump}>↓ ไปคำตอบล่าสุด</button>
          </div>
        )}
        <div className={canType ? "box" : "box off"}>
          <label className="sr" htmlFor="box">ถึง Codex</label>
          <textarea
            id="box"
            ref={box}
            rows={1}
            value={text}
            disabled={!canType}
            aria-describedby="hint"
            placeholder={phase === "starting" ? "รอ Codex เปิดเสร็จ" : phase === "start_error" ? "ส่งได้เมื่อเปิด Codex สำเร็จ" : "ถาม Codex"}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={onKeyDown}
          />
          {working ? (
            <>
              <span className="spin" aria-hidden="true" />
              <button className="btn stop" type="button" aria-label="หยุด (Esc)" title="หยุด (Esc)" onClick={stop}>
                <svg viewBox="0 0 18 18" aria-hidden="true"><rect x="5" y="5" width="8" height="8" rx="1.5" fill="currentColor" /></svg>
              </button>
            </>
          ) : (
            <button className="btn send" type="button" aria-label="ส่ง (Enter)" title="ส่ง (Enter) · Shift+Enter ขึ้นบรรทัดใหม่" disabled={!canSend} onClick={sendFromBox}>
              <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M9 15V4M4 8.5L9 3.5l5 5" fill="none" stroke="currentColor" strokeWidth="2" /></svg>
            </button>
          )}
        </div>
        <p className={tooLong || busy ? "hint" : "hint sr"} id="hint">
          {tooLong ? "ข้อความยาวเกินไป ลองตัดให้สั้นลง"
            : busy ? "Codex ยังตอบรอบก่อนอยู่ ส่งได้เมื่อตอบเสร็จ"
            : working ? <>Esc หยุด<span> · พิมพ์ข้อความถัดไปรอไว้ได้</span></>
            : <>Enter ส่ง<span> · Shift+Enter ขึ้นบรรทัดใหม่</span></>}
        </p>
      </footer>
    </>
  );
}

/** One turn. Memoized: a piece re-renders only the running turn, not the whole list. */
const TurnView = memo(function TurnView({ turn: t, now, canAct, onAct }: { turn: Turn; now: number; canAct: boolean; onAct: (t: Turn) => void }) {
  const paras = paragraphs(t.text);
  let body: React.ReactNode;
  if (t.state === "waiting") body = <p className="wait" role="status">{waitingText(now - t.sentAt)}</p>;
  else {
    body = (
      <>
        {paras.map((p, i) => (
          <p key={i}>
            {p}
            {t.state === "stream" && i === paras.length - 1 && <span className="mark" aria-hidden="true" />}
          </p>
        ))}
        {t.state === "stream" && paras.length === 0 && <p><span className="mark" aria-hidden="true" /></p>}
        {t.state === "stopped" && <p className="after">{paras.length ? "หยุดแล้ว คำตอบที่ได้มาแล้วยังอยู่" : "หยุดแล้ว"}</p>}
        {(t.state === "done" || t.state === "stopped") && t.text !== "" && <Copy text={t.text} />}
        {t.state === "error" && <ErrorBox kind={t.kind ?? "internal"} used={t.used} canAct={canAct} onAct={() => onAct(t)} />}
      </>
    );
  }
  return (
    <>
      {t.restarted && <p className="after note" role="status">เปิด Codex ใหม่แล้ว Codex จะจำบทสนทนาก่อนหน้านี้ไม่ได้</p>}
      <p className="you" data-turn={t.id}><span className="sr">คุณ: </span>{t.you}</p>
      <div className="codex"><span className="sr">Codex: </span>{body}</div>
    </>
  );
});

const COPIED = { idle: "คัดลอก", done: "คัดลอกแล้ว", failed: "คัดลอกไม่ได้" };

/** Copies a finished answer (web clipboard API, no Tauri permission); says how it went for 2 s */
function Copy({ text }: { text: string }) {
  const [result, setResult] = useState<keyof typeof COPIED>("idle");
  const [presses, setPresses] = useState(0); // each copy shows its result for a full 2 s
  useEffect(() => {
    if (result === "idle") return;
    const timer = setTimeout(() => setResult("idle"), 2000);
    return () => clearTimeout(timer);
  }, [result, presses]);
  const copy = () =>
    copyText(text).then(
      () => (setResult("done"), setPresses((n) => n + 1)),
      () => (setResult("failed"), setPresses((n) => n + 1)),
    );
  return (
    <>
      <button className="copy label" type="button" onClick={copy}>{COPIED[result]}</button>
      <span className="sr" role="status">{result === "idle" ? "" : COPIED[result]}</span>
    </>
  );
}

function ErrorBox({ kind, used, canAct, onAct, actionRef }: { kind: string; used?: boolean; canAct: boolean; onAct: () => void; actionRef?: React.Ref<HTMLButtonElement> }) {
  const c = errorCopy(kind);
  return (
    <div className="err" role="alert">
      <h2>
        <svg viewBox="0 0 18 18" aria-hidden="true">
          <circle cx="9" cy="9" r="8" fill="var(--err)" />
          <rect x="8" y="4" width="2" height="6.5" fill="var(--err-glyph)" />
          <rect x="8" y="12" width="2" height="2" fill="var(--err-glyph)" />
        </svg>
        {c.title}
      </h2>
      <p>
        {c.body}
        {c.code && <> <code>{c.code}</code></>}
      </p>
      {c.action !== "none" && !used && (
        <button ref={actionRef} className="act label" type="button" disabled={!canAct} onClick={onAct}>{c.label}</button>
      )}
    </div>
  );
}
