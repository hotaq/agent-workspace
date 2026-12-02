// Proposed markup from audit.md (#3 copy, #4 one-row text box, #6 status phase) on top of states.html. Design sketch only.
window.applyProposal = (s) => {
  // #4: the visible label "ถึง Codex" becomes a screen-reader label; the hint moves under the box
  const box = document.querySelector(".box");
  const row = box.querySelector(".row");
  const label = row.querySelector("label");
  const hint = row.querySelector(".hint");
  const btn = row.querySelector(".btn");
  label.className = "sr";
  box.prepend(label);
  box.append(btn);
  const below = document.createElement("p");
  below.className = "below";
  below.innerHTML = hint.innerHTML;
  box.after(below);
  row.remove();

  // #6: the status square needs to know the phase
  const st = document.querySelector(".status");
  st.dataset.phase = ["waiting", "stream", "long"].includes(s) ? "working" : s === "start-error" ? "error" : s === "starting" ? "starting" : "ready";

  // #3: shorter intro copy
  if (s === "empty") {
    const ps = document.querySelectorAll(".blank > p");
    ps[0].textContent = "Codex ตอบเป็นข้อความเท่านั้น ยังรันคำสั่งหรือแก้ไฟล์ในเครื่องไม่ได้";
    ps[1].textContent = "แชตนี้ไม่ถูกบันทึก ปิดแอปแล้วจะหายไป · ข้อความแรกอาจรอนานกว่าปกติ";
  }
  if (s === "starting") document.querySelector(".blank > p").textContent = "พิมพ์ได้เมื่อเปิดเสร็จ · 3 วิ";
};
