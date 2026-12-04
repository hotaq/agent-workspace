// Every word the app's own screen says, in one place (Engineering Lead, S9): buttons, labels, group headings,
// placeholders, hints, statuses, error copy and aria-labels. Chat text and chat titles are the owner's own and never
// come from here. The owner chose English for the screen: UX/UI's table (Shared/Transfers/s9-system/copy-en.md)
// replaces these values in one change; code and tests only ever read them from here.

/** Seconds, and from 60 s minutes and seconds, as the waiting lines show them */
const elapsed = (ms: number) => {
  const s = Math.max(0, Math.floor(ms / 1000));
  return s < 60 ? `${s} วิ` : `${Math.floor(s / 60)} นาที ${s % 60} วิ`;
};

export const T = {
  app: "agent-workspace",
  /** Header status after "Codex · " */
  status: { starting: "กำลังเปิด", start_error: "เปิดไม่ได้", ready: "พร้อม", working: "กำลังทำงาน", stopping: "กำลังหยุด" },
  /** Said by the screen reader after the status, when a message was queued */
  queuedSaid: "ต่อคิวแล้ว",

  // the empty chat and starting (S5)
  startingTitle: "กำลังเปิด Codex",
  openingChat: (title: string) => `กำลังเปิดแชต “${title}”`,
  emptyTitle: "ถาม Codex ได้เลย",
  emptyTextOnly: "Codex ตอบเป็นข้อความเท่านั้น ยังรันคำสั่งหรือแก้ไฟล์ในเครื่องไม่ได้",
  emptySaved: "แชตนี้บันทึกไว้ในเครื่อง ปิดแอปแล้วเปิดกลับมาคุยต่อได้ · ข้อความแรกอาจรอนานกว่าปกติ",
  waiting: (ms: number) => `กำลังรอคำตอบ · ${elapsed(ms)}`,
  starting: (ms: number) => `พิมพ์ได้เมื่อเปิดเสร็จ · ${elapsed(ms)}`,
  restarting: (ms: number) => `กำลังเปิด Codex ใหม่ · ${elapsed(ms)}`,

  // turns
  you: "คุณ: ",
  youSteered: "คุณแทรก: ",
  steerLabel: "แทรกระหว่างตอบ",
  stopped: "หยุดแล้ว",
  stoppedKept: "หยุดแล้ว คำตอบที่ได้มาแล้วยังอยู่",
  notSaved: "ไม่ได้บันทึกคำตอบ เพราะรอบนี้หยุดก่อนตอบเสร็จ",
  restarted: "เปิด Codex ใหม่แล้ว Codex ยังจำแชตนี้ได้ ยกเว้นคำตอบที่ค้างอยู่ตอนปิดตัว",
  jump: "↓ ไปคำตอบล่าสุด",
  copy: { idle: "คัดลอก", done: "คัดลอกแล้ว", failed: "คัดลอกไม่ได้" },

  // the box (S4, S7)
  boxLabel: "ถึง Codex",
  placeholder: {
    stopping: "รอหยุดเสร็จ",
    opening: "รอเปิดแชตเสร็จ",
    starting: "รอ Codex เปิดเสร็จ",
    openFailed: "ส่งได้เมื่อเปิดแชตสำเร็จ",
    startFailed: "ส่งได้เมื่อเปิด Codex สำเร็จ",
    working: "ถาม Codex · Enter แทรก",
    ready: "ถาม Codex",
  },
  send: "ส่ง (Enter)",
  sendTitle: "ส่ง (Enter) · Shift+Enter ขึ้นบรรทัดใหม่",
  stop: "หยุด (Esc)",
  stopping: "กำลังหยุด",
  steer: "แทรกเข้าไปในคำตอบนี้ (Enter)",
  steerTitle: "แทรกเข้าไปในคำตอบนี้ (Enter) · Tab ต่อคิว",
  hint: {
    tooLong: "ข้อความยาวเกินไป ลองตัดให้สั้นลง",
    busy: "Codex ยังตอบรอบก่อนอยู่ ส่งได้เมื่อตอบเสร็จ",
    /** "Enter … · [Tab] …": the key between the two parts is drawn as a key */
    steer: ["Enter แทรกเข้าไปในคำตอบนี้ · ", "Tab", " ต่อคิวไว้ส่งทีหลัง"],
    /** the first part shows, the second is for screen readers only on a narrow window (app.css) */
    working: ["Esc หยุด", " · Enter แทรก · Tab ต่อคิว"],
    ready: ["Enter ส่ง", " · Shift+Enter ขึ้นบรรทัดใหม่"],
    stopping: "กำลังหยุด ส่งได้เมื่อหยุดเสร็จ",
    stoppingLong: (ms: number) => `ยังรอ Codex หยุด · ${elapsed(ms)} · ข้อความในกล่องยังอยู่`,
  },
  notice: { queue_back: "ข้อความที่รอส่งกลับมาอยู่ในกล่องแล้ว", steer_back: "แทรกไม่ได้ ข้อความกลับมาอยู่ในกล่องแล้ว" },
  queue: {
    group: "ข้อความที่รอส่ง",
    edit: (text: string) => `แก้ข้อความที่รอส่ง: ${text}`,
    editTitle: "คลิกเพื่อแก้",
    label: "รอส่ง · ",
    drop: "ลบข้อความที่รอส่ง",
  },

  // errors (S2, S8)
  error: {
    retryStart: "ลองเปิด Codex อีกครั้ง",
    restart: "เปิด Codex ใหม่",
    resend: "ส่งข้อความเดิมอีกครั้ง",
    retry: "ลองอีกครั้ง",
    not_installed: { title: "ไม่พบ Codex ในเครื่องนี้", body: "แอปนี้คุยผ่านโปรแกรม Codex CLI ติดตั้ง Codex แล้วกดลองเปิดอีกครั้ง" },
    not_signed_in: { title: "Codex ยังไม่ได้ลงชื่อเข้าใช้", body: "เปิด Terminal แล้วรันคำสั่งนี้หนึ่งครั้ง จากนั้นกดลองเปิดอีกครั้ง" },
    wrong_version: { title: "แอปยังไม่รองรับ Codex เวอร์ชันที่ติดตั้งอยู่", body: "อัปเดตแอปหรือเปลี่ยน Codex เป็นเวอร์ชันที่แอปรองรับ แล้วกดลองเปิดอีกครั้ง" },
    process_died: { title: "Codex ปิดตัวไปก่อนตอบเสร็จ", body: "ข้อความกลับมาอยู่ในกล่องแล้ว ส่งอีกครั้งได้เลย Codex จะเปิดใหม่และยังจำแชตนี้ได้ ยกเว้นคำตอบที่ค้างอยู่" },
    unsafe_folder: { title: "โฟลเดอร์แชตต้องว่าง", body: "ย้ายไฟล์ในโฟลเดอร์นี้ไปไว้ที่อื่น แล้วกดลองอีกครั้ง" },
    timeout: { title: "Codex ไม่ตอบภายใน 2 นาที", body: "รอบนี้ถูกยกเลิกแล้ว บทสนทนายังคุยต่อได้" },
    turn_failed: { title: "Codex ตอบรอบนี้ไม่สำเร็จ", body: "ลองส่งอีกครั้ง ถ้ายังไม่ได้อาจถึงขีดจำกัดการใช้งานของ Codex" },
    text_too_long: { title: "ข้อความยาวเกินไป", body: "ข้อความยาวเกิน 64 KB ลองตัดให้สั้นลงแล้วส่งใหม่" },
    other: { title: "เกิดข้อผิดพลาดระหว่างคุยกับ Codex", body: "ลองเปิด Codex ใหม่ ข้อความบนจอยังอยู่ครบ" },
    openTitle: "เปิดแชตนี้ไม่ได้",
    openAgain: "แชตยังอยู่ในเครื่อง กดลองอีกครั้งได้",
    missing: "ไม่พบไฟล์ของแชตนี้ในเครื่องแล้ว",
    notOurs: "แชตนี้ไม่ใช่แชตของแอปนี้",
    unsafe: "Codex ไม่รับการตั้งค่าที่ปลอดภัยของแอปสำหรับแชตนี้",
  },

  // the chat list (S8)
  list: {
    nav: "แชตที่บันทึก",
    toggle: "แชตที่บันทึกไว้",
    toggleTitle: "แชตที่บันทึกไว้ (⌘\\)",
    marksBoth: " · มีแชตที่ตอบเสร็จและแชตที่ตอบไม่สำเร็จ",
    marksError: " · มีแชตที่ตอบไม่สำเร็จ",
    marksDone: " · มีแชตที่ตอบเสร็จ",
    hide: "ซ่อนรายการแชต",
    hideTitle: "ซ่อนรายการแชต (⌘\\)",
    loading: "กำลังโหลดรายการแชต",
    failed: "โหลดรายการแชตไม่ได้",
    empty: "ยังไม่มีแชตที่บันทึก แชตใหม่จะขึ้นที่นี่หลังส่งข้อความแรก",
    more: "ดูแชตก่อนหน้านี้",
    /** a saved chat with no title, and the name of the open chat before it has one */
    untitled: "แชต",
    newChat: "แชตใหม่",
    newChatTitle: "แชตใหม่ (⌘N)",
    newChatKeys: "⌘N",
    working: "กำลังทำงาน",
    stopping: "กำลังหยุด",
    done: "ตอบเสร็จ",
    error: "ตอบไม่สำเร็จ",
    group: { today: "วันนี้", yesterday: "เมื่อวาน", earlier: "ก่อนหน้านี้" },
    months: ["ม.ค.", "ก.พ.", "มี.ค.", "เม.ย.", "พ.ค.", "มิ.ย.", "ก.ค.", "ส.ค.", "ก.ย.", "ต.ค.", "พ.ย.", "ธ.ค."],
  },

  // search (S9)
  search: {
    open: "ค้นหาแชต",
    openTitle: "ค้นหาแชต (⌘F)",
    placeholder: "ค้นหาแชต",
    field: "ค้นหาแชตจากชื่อ",
    close: "ปิดการค้นหา",
    loading: "กำลังค้นแชตก่อนหน้านี้",
    failed: "ค้นแชตก่อนหน้านี้ไม่ได้ ที่เห็นคือแชตที่โหลดไว้แล้ว",
    noMatch: (q: string) => `ไม่พบแชตที่ชื่อมี “${q.trim()}”`,
    found: (n: number) => `พบ ${n} แชต`,
  },
} as const;

export type GroupKey = keyof typeof T.list.group;
