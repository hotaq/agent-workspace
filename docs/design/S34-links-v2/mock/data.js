// S34 Links mock: made-up data only. ?n=4|18|200  &long=1  &only=all (All chats memories, nothing else)  &same=1|2 (pairs inside All chats)
const P = new URLSearchParams(location.search || document.documentElement.dataset.q || "");
const LONG = P.get("long"), COUNT = +P.get("n") || 18;
const BOTS = { rev: [LONG ? "ผู้ช่วยตรวจโค้ดและเขียนสรุปการเปลี่ยนแปลงประจำสัปดาห์ของทีม" : "Code review", "#8466c9"], tut: [LONG ? "StatisticsAndProbabilityStudyHelperForFinals" : "Study helper", "#3f9e95"], tri: ["Trip planner", "#4f7fd6"] };
/** id, name, kind: 0 All chats, 1 bots and ideas, 2 notes */
const G = [["all", "All chats", 0], ["rev", BOTS.rev[0], 1], ["tut", BOTS.tut[0], 1], ["tri", BOTS.tri[0], 1], ["idea", "Ideas, not saved", 1], ["study", "Notes · Study", 2], ["work", "Notes · Work", 2], ["home", "Notes · Home", 2]];
let N = {
  a1: { g: "all", pin: 1, t: "ตอบเป็นภาษาไทยเสมอ" },
  a2: { g: "all", t: "ตอบสั้น ๆ ไม่ต้องทักทายยาว" },
  a3: { g: "all", t: "สอบปลายภาควิชาสถิติวันที่ 12 มีนาคม เวลา 9 โมงเช้า" },
  a4: { g: "all", t: "โปรเจกต์ demo-app ใช้ Node 18" },
  a5: { g: "all", t: "อธิบายทุกคำตอบอย่างละเอียด พร้อมตัวอย่างอย่างน้อยสองข้อ" },
  a6: { g: "all", web: 1, t: "สอบปลายภาควิชาสถิติวันที่ 19 มีนาคม เวลา 9 โมงเช้า ห้อง 204" },
  r1: { g: "rev", pin: 1, t: "รันเทสต์ทั้งหมดก่อนบอกว่าแก้บั๊กเสร็จแล้ว" },
  r2: { g: "rev", t: "เขียนรีวิวเป็นข้อ ๆ เรียงจากเรื่องสำคัญที่สุด" },
  r3: { g: "rev", t: "ก่อนบอกว่าแก้เสร็จ ต้องรันเทสต์ให้ผ่านทุกครั้ง" },
  s1: { g: "tut", t: "ตอนติวให้ถามกลับทีละข้อ อย่าเพิ่งเฉลย" },
  t1: { g: "tri", t: "ถ้าเที่ยวในประเทศ ชอบนั่งรถไฟมากกว่าเครื่องบิน" },
  n1: { g: "study", note: "แผนอ่านสอบสถิติ", t: "อ่านบทที่ 1 ถึง 4 ให้จบก่อนสิ้นเดือนกุมภาพันธ์ แล้วทำข้อสอบเก่าสามชุด" },
  n2: { g: "study", note: "สรุปสูตรสถิติ", t: "ค่าเฉลี่ย ส่วนเบี่ยงเบนมาตรฐาน และช่วงความเชื่อมั่น ทวนก่อนนอนทุกคืน" },
  n3: { g: "work", note: "บันทึกอัปเกรด demo-app", t: "10 ธ.ค. ย้าย demo-app ไป Node 22 แล้ว เทสต์ผ่านทั้งหมด" },
  n4: { g: "work", note: "เช็กลิสต์ก่อนส่งงาน", t: "1. รันเทสต์\n2. ลองเปิดบน iPad\n3. อ่าน diff อีกรอบ" },
  n5: { g: "home", note: "ของที่ต้องเตรียมไปเชียงใหม่", t: "เสื้อกันหนาว ผ้าพันคอ รองเท้าเดิน\nบัตรประชาชน ตั๋วรถไฟ\nที่ชาร์จมือถือ แบตสำรอง" },
  n6: { g: "home", note: "ทริปเชียงใหม่", t: "รถไฟออกคืนวันที่ 9 ถึงเช้าวันที่ 10 กลับวันที่ 13" },
  n7: { g: "home", note: "จัดกระเป๋าเชียงใหม่", t: "เสื้อกันหนาว 2 ตัว รองเท้าเดิน\nที่ชาร์จกับแบตสำรอง\nยาแก้ปวดหัว ร่มพับ\nของฝากให้เจ้าของบ้าน" },
};
/** ids: a stale link's first is the old memory; an idea's are what its draft came from */
let E = [
  { id: "exam", k: "con", ids: ["a3", "a6"], why: "วิชาเดียวกัน แต่วันสอบไม่ตรงกัน" },
  { id: "tone", k: "con", ids: ["a2", "a5"], why: "ข้อหนึ่งให้ตอบสั้น อีกข้อให้ตอบละเอียด" },
  { id: "test", k: "dup", ids: ["r1", "r3"], why: "ทั้งสองข้อบอกให้รันเทสต์ก่อนบอกว่าแก้เสร็จ", draft: "ก่อนบอกว่าแก้บั๊กเสร็จ ให้รันเทสต์ทั้งหมดจนผ่านทุกครั้ง" },
  { id: "pack", k: "dup", ids: ["n5", "n7"], why: "เป็นรายการของที่ต้องเตรียมไปเชียงใหม่ทั้งคู่" },
  { id: "node", k: "old", ids: ["a4", "n3"], why: "บันทึกบอกว่าย้ายไป Node 22 แล้วเมื่อ 10 ธ.ค.", draft: "โปรเจกต์ demo-app ใช้ Node 22" },
  { id: "plan", k: "idea", ids: ["n1", "n2"], why: "ร่างจากโน้ต 2 เรื่องใน Study", draft: "ติวสถิติ: ทบทวนสูตรทุกคืน แล้วทำข้อสอบเก่าสามชุดหลังอ่านจบบทที่ 4" },
  { id: "x1", k: "rel", ids: ["r1", "n4"] }, { id: "x2", k: "rel", ids: ["t1", "n6"] }, { id: "x3", k: "rel", ids: ["a3", "n1"] },
];
const keepOnly = (ids) => { N = Object.fromEntries(ids.map((id) => [id, N[id]])); E = E.filter((e) => e.ids.every((id) => N[id])); };

if (COUNT === 4) keepOnly(["a3", "a6", "a4", "n3"]);
if (P.get("s") === "fewnow") keepOnly(["a3", "a6", "a4"]); // one was deleted while the page is open; its link is gone, one is left
if (COUNT === 3) { keepOnly(["a1", "a3", "n3"]); E = []; }
// an All chats memory and a bot's: ?cross=con|dup|old|new|web
const CROSS = P.get("cross");
if (CROSS) {
  N.t2 = CROSS === "con" ? { g: "rev", t: "อธิบายทุกข้อในรีวิวอย่างละเอียด พร้อมตัวอย่างโค้ดที่แก้แล้ว" } : CROSS === "dup" ? { g: "rev", t: "ตอบสั้น ไม่ต้องเกริ่นหรือทักทายก่อนเริ่มรีวิว" } : { g: "rev", t: CROSS === "new" ? "demo-app ย้ายไป Node 22 แล้ว" : "demo-app ยังใช้ Node 16" };
  if (CROSS === "web") N.a4.web = 1;
  const of = { con: ["con", ["a2", "t2"], "ทุกแชตให้ตอบสั้น แต่บอตนี้ให้อธิบายละเอียด"], dup: ["dup", ["a2", "t2"], "บอกให้ตอบสั้นและไม่ต้องทักทายเหมือนกัน"], old: ["old", ["t2", "a4"], "ความจำของบอตบอกเวอร์ชันที่เก่ากว่า"], new: ["old", ["a4", "t2"], "ความจำของบอตบอกเวอร์ชันที่ใหม่กว่า"], web: ["con", ["a4", "t2"], "บอกเวอร์ชัน Node ไม่ตรงกัน"] }[CROSS];
  E = [{ id: "cross", k: of[0], ids: of[1], why: of[2] }, ...E.filter((e) => e.id !== "tone" && e.id !== "node")];
  delete N.a5;
}
// a memory beside a note, both about the same thing: "Delete memory" may leave a bot without the text
if (P.get("beside")) { N.a7 = { g: "all", t: "รถไฟไปเชียงใหม่ออกคืนวันที่ 9 กลับถึงกรุงเทพฯ วันที่ 13" }; E.splice(2, 0, { id: "train", k: "dup", ids: ["a7", "n6"], why: "โน้ตมีวันเดินทางชุดเดียวกัน", draft: "ไปเชียงใหม่ด้วยรถไฟ ออกคืนวันที่ 9 กลับวันที่ 13" }); }
if (LONG) {
  N.a3.t = "สอบปลายภาควิชาสถิติและความน่าจะเป็นสำหรับวิศวกรรมคอมพิวเตอร์วันที่ 12 มีนาคม เวลา 9 โมงเช้า อาคารเรียนรวมชั้น 4 ห้องใหญ่ฝั่งทิศตะวันออก ให้ไปถึงก่อนเวลาอย่างน้อยสามสิบนาที นำบัตรนักศึกษา ดินสอ 2B ยางลบ และเครื่องคิดเลขรุ่นที่คณะอนุญาตไปด้วยทุกครั้ง ห้ามนำสมุดจดหรือโทรศัพท์เข้าห้องสอบเด็ดขาด";
  N.a4.t = "https://docs.example.com/demo-app/very/long/path/without/any/space/upgrade-node-18-guide";
  N.n3.note = "บันทึกการอัปเกรดระบบและเครื่องมือทั้งหมดของโปรเจกต์ demo-app ประจำไตรมาสที่สี่ พร้อมรายการปัญหาที่พบ";
}
if (P.get("only") === "all") {
  const all = ["ชอบโค้ดที่อ่านง่ายมากกว่าสั้นที่สุด", "ใช้ภาษาอังกฤษในชื่อตัวแปร", "ส่งงานวันศุกร์ก่อนบ่ายสาม", "ประชุมทีมทุกวันพุธ 10 โมง", "ประชุมทีมย้ายไปวันพฤหัส 10 โมง", "ใช้ pnpm แทน npm", "ติดตั้งแพ็กเกจด้วย pnpm เท่านั้น", "แพ้ถั่วลิสง", "ตื่นเช้า เริ่มงานเจ็ดโมง"];
  all.forEach((t, i) => { N[`b${i}`] = { g: "all", t }; });
  keepOnly(Object.keys(N).filter((id) => N[id].g === "all"));
  E.push({ id: "meet", k: "old", ids: ["b3", "b4"], why: "ข้อใหม่บอกว่าย้ายวันแล้ว" }, { id: "pnpm", k: "dup", ids: ["b5", "b6"], why: "บอกให้ใช้ pnpm ทั้งคู่" }, { id: "code", k: "rel", ids: ["b0", "b1"] });
}
// suggestions between two All chats memories. 1: related links meet them in the gutter. 2: more of them than there is room for lines
const SAME = P.get("same");
if (SAME) {
  const all = ["Keep answers short. Skip the long introduction.", "ตอบสั้น ๆ ไม่ต้องเกริ่นนำยาว", "Write in British English.", "The team meeting is every Monday at 9:00.", "ประชุมทีมทุกวันอังคาร เวลา 10:00 น.", "The office is on Rama 4 Road.", "Version 1.4 is planned for October 2026.", "Invoices must be paid within 30 days."];
  const notes = [["home", "Backup steps"], ["home", "How I back up"], ["none", "Reading list"], ["work", "Office move"], ["work", "Release log"], ["work", "Invoice rules"]];
  G.splice(-1, 0, ["none", "Notes · No category", 2]); G.sort((a, b) => a[2] - b[2] || (a[2] === 2 ? a[1].localeCompare(b[1]) : 0));
  N = Object.fromEntries([...all.map((t, i) => [`a${i + 1}`, { g: "all", t }]), ...notes.map(([g, note], i) => [`n${i + 1}`, { g, note, t: note }])]);
  E = [
    { id: "x1", k: "rel", ids: ["a1", "a3"] }, { id: "x2", k: "rel", ids: ["a2", "a3"] }, // first on purpose: they must not take the place of a suggestion
    { id: "short", k: "dup", ids: ["a1", "a2"], why: "Both ask for short answers." }, { id: "meet", k: "con", ids: ["a4", "a5"], why: "Two times for the same meeting." },
    { id: "move", k: "old", ids: ["a6", "n4"], why: "The note says the office moved." }, { id: "plan", k: "old", ids: ["a7", "n5"], why: "The note has a newer date." },
    { id: "pay", k: "con", ids: ["a8", "n6"], why: "The note says 15 days." }, { id: "back", k: "dup", ids: ["n1", "n2"], why: "The same steps twice." },
  ];
  if (SAME === "2") {
    N.a2.t = "ตอบให้ละเอียดทุกครั้ง พร้อมตัวอย่างและที่มาของข้อมูล"; N.a3.t = "Answer in two sentences at most.";
    E = [{ id: "s1", k: "con", ids: ["a1", "a2"], why: "One asks for short answers, the other for long ones." }, { id: "s2", k: "dup", ids: ["a1", "a3"], why: "Both ask for short answers." }, { id: "s3", k: "con", ids: ["a3", "a2"], why: "One asks for short answers, the other for long ones." }, ...E.filter((e) => ["meet", "move", "back"].includes(e.id))];
  }
}
// 200 items: 30 links, the most one run gives, over every group; the other items have no link
const MORE = {};
if (COUNT >= 200) {
  const topics = "งบประมาณค่าไฟ|วันส่งรายงานกลุ่ม|เวลาซ้อมวิ่งตอนเช้า|วิธีตั้งชื่อไฟล์รูป|รหัสสีของแบรนด์ร้าน|รายการหนังสือที่อยากอ่าน|ตารางเรียนภาษาญี่ปุ่น|สูตรกาแฟดริป|ขนาดภาพหน้าปก|การสำรองข้อมูลทุกวันอาทิตย์|เวอร์ชันฐานข้อมูลที่ใช้|กติกาตั้งชื่อ branch|ร้านอาหารที่จองไว้|เบอร์ห้องประชุมใหญ่|วันนัดหมอฟัน|แบบอักษรสำหรับสไลด์|รอบรดน้ำต้นไม้|วิธีเขียนข้อความ commit|รายชื่อของขวัญปีใหม่|เส้นทางปั่นจักรยาน".split("|");
  const where = [["all", "all"], ["all", "work"], ["rev", "rev"], ["all", "tut"], ["study", "study"], ["home", "tri"], ["all", "home"], ["work", "study"], ["tut", "study"], ["all", "all"]];
  const say = { con: ["ให้ใช้แบบแรกเสมอ", "เปลี่ยนไปใช้แบบที่สองแทน"], dup: ["จดไว้ให้ทำทุกครั้ง", "อย่าลืมทำทุกครั้ง"], old: ["ยังใช้แบบเดิมของปีที่แล้ว", "ปรับใหม่แล้วเมื่อต้นเดือน"], rel: ["ดูรายละเอียดก่อนเริ่ม", "มีตัวอย่างประกอบ"] };
  topics.forEach((topic, i) => {
    let [ga, gb] = where[i % where.length]; const k = ["dup", "con", "rel", "old", "dup", "con", "rel"][i % 7];
    if (k === "old" && G.find((g) => g[0] === ga)[2] === 2) [ga, gb] = [gb, ga];
    if (k === "old" && G.find((g) => g[0] === ga)[2] === 2) ga = "all"; // the old one is always a memory
    [ga, gb].forEach((g, j) => { const t = `${topic} ${say[k][j]}`; N[`z${i}${j}`] = { g, t, ...(G.find((x) => x[0] === g)[2] === 2 && { note: t }) }; });
    E.push({ id: `z${i}`, k, ids: [`z${i}0`, `z${i}1`], why: "เรื่องเดียวกันในสองที่" });
  });
  E.push({ id: "z20", k: "idea", ids: ["z40", "z60", "z110", "s1", "n4"], why: "ร่างจาก 5 รายการ", draft: "ทำเช็กลิสต์ก่อนเริ่มงานทุกครั้ง แล้วจดผลไว้ในโน้ตเดียวกัน" });
  const left = COUNT - Object.keys(N).length, part = [["all", 0.24], ["rev", 0.16], ["tut", 0.12], ["tri", 0.08], ["study", 0.16], ["work", 0.14]];
  for (const [g, f] of part) MORE[g] = Math.floor(left * f);
  MORE.home = left - Object.values(MORE).reduce((a, b) => a + b, 0);
}
const TOTAL = Object.keys(N).length + Object.values(MORE).reduce((a, b) => a + b, 0);
