// The "คัดลอก" button: under a finished answer (S5) and on each code block (S6).
import { useEffect, useState } from "react";
import { copyText } from "./chat.ts";

const COPIED = { idle: "คัดลอก", done: "คัดลอกแล้ว", failed: "คัดลอกไม่ได้" };

/** Copies `text` (web clipboard API, no Tauri permission); says how it went for 2 s after each press */
export function Copy({ text, className }: { text: string; className: string }) {
  const [result, setResult] = useState<keyof typeof COPIED>("idle");
  const [presses, setPresses] = useState(0);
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
      <button className={className} type="button" onClick={copy}>{COPIED[result]}</button>
      <span className="sr" role="status">{result === "idle" ? "" : COPIED[result]}</span>
    </>
  );
}
