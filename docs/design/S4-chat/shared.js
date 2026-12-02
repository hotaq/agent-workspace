// Shared data and behaviour for the three S4 direction mockups. Static mockup: no Tauri calls.
// URL: ?state=starting|empty|waiting|stream|stopped|error &err=not_installed|not_signed_in|process_died|timeout &w=narrow
// Every control moves the mockup to the state the real app would reach (see README "Controls").
const S = (() => {
  const q = new URLSearchParams(location.search);
  const state = q.get("state") || "empty";
  const err = q.get("err") || "timeout";

  // Sample conversation (labelled on screen as sample text, R-38).
  const turns = [
    {
      you: "อธิบายสั้น ๆ ว่า process กับ thread ต่างกันยังไง",
      codex:
        "process คือโปรแกรมที่กำลังรันอยู่ มีหน่วยความจำของตัวเองแยกจากโปรแกรมอื่น ส่วน thread คือเส้นทางการทำงานย่อยภายใน process เดียวกัน ทุก thread ใช้หน่วยความจำก้อนเดียวกัน\n\nผลคือสร้าง thread ใหม่ได้ถูกกว่าสร้าง process ใหม่ แต่ต้องระวังไม่ให้หลาย thread แก้ข้อมูลเดียวกันพร้อมกัน ส่วน process ที่พังจะไม่ลาก process อื่นพังตาม",
      first: "7.7",
    },
    {
      you: "แล้วควรใช้อันไหนตอนไหน",
      codex:
        "ใช้ thread เมื่องานย่อยต้องอ่านเขียนข้อมูลชุดเดียวกันบ่อย ๆ เช่น โหลดไฟล์อยู่เบื้องหลังขณะที่หน้าจอยังตอบสนอง\n\nใช้ process แยกเมื่ออยากให้ส่วนหนึ่งพังได้โดยไม่ลากทั้งแอปไปด้วย แอปนี้เองก็รัน Codex เป็น process แยก ถ้า Codex ปิดตัวกลางทาง หน้าจอยังอยู่และบอกคุณได้ว่าเกิดอะไรขึ้น",
      first: "2.4",
    },
  ];
  // Where the stream is cut in the mid-stream / stopped / died screens (mid-sentence on purpose).
  const cut = turns[1].codex.indexOf("โดยไม่ลาก") + "โดยไม่ลาก".length;
  const partial = turns[1].codex.slice(0, cut);

  // Typed errors from S3 (`kind`). Copy never shows Codex's own text.
  const errors = {
    not_installed: {
      where: "start",
      title: "ไม่พบ Codex ในเครื่องนี้",
      body: "แอปนี้คุยผ่านโปรแกรม Codex CLI ติดตั้ง Codex แล้วกดลองเปิดอีกครั้ง",
      action: "ลองเปิด Codex อีกครั้ง",
      next: "starting",
    },
    not_signed_in: {
      where: "start",
      title: "Codex ยังไม่ได้ลงชื่อเข้าใช้",
      body: "เปิด Terminal แล้วรันคำสั่งนี้หนึ่งครั้ง จากนั้นกดลองเปิดอีกครั้ง",
      cmd: "codex login",
      action: "ลองเปิด Codex อีกครั้ง",
      next: "starting",
    },
    process_died: {
      where: "turn",
      title: "Codex ปิดตัวไปก่อนตอบเสร็จ",
      body: "ข้อความบนจอยังอยู่ครบ แต่ Codex ที่เปิดใหม่จะจำบทสนทนาก่อนหน้านี้ไม่ได้",
      action: "เปิด Codex ใหม่",
      next: "starting",
      partial: true,
    },
    timeout: {
      where: "turn",
      title: "Codex ไม่ตอบภายใน 2 นาที",
      body: "รอบนี้ถูกยกเลิกแล้ว บทสนทนายังคุยต่อได้",
      action: "ส่งข้อความเดิมอีกครั้ง",
      next: "waiting",
    },
  };
  const E = errors[err] || errors.timeout;

  // Phase of the screen, derived from state.
  const startErr = state === "error" && E.where === "start";
  const working = state === "waiting" || state === "stream";
  const canType = !startErr && state !== "starting";

  const go = (s, extra = "") => {
    const p = new URLSearchParams(location.search);
    p.set("state", s);
    p.delete("err");
    location.search = p.toString() + extra;
  };

  // Enter sends, Shift+Enter is a new line, Escape stops while working.
  function wire({ box, send, stop }) {
    if (box) {
      box.addEventListener("keydown", (e) => {
        if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
          e.preventDefault();
          if (!working && box.value.trim()) go("waiting");
        }
        if (e.key === "Escape" && working) go("stopped");
      });
      box.addEventListener("input", () => send && (send.disabled = working || !box.value.trim()));
    }
    if (send) send.addEventListener("click", () => go("waiting"));
    if (stop) stop.addEventListener("click", () => go("stopped"));
    document.querySelectorAll("[data-go]").forEach((b) => b.addEventListener("click", () => go(b.dataset.go)));
  }

  const esc = (t) => t.replace(/[&<>]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;" })[c]);
  const paras = (t) => esc(t).split("\n\n").map((p) => `<p>${p}</p>`).join("");
  const tag = () => `<p class="sample-tag">mockup · ข้อความตัวอย่าง</p>`;

  return { q, state, err, E, turns, partial, startErr, working, canType, go, wire, esc, paras, tag };
})();
