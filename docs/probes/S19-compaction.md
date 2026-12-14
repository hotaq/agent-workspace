# S19 สำรวจสัญญาณย่อบริบท

ตรวจจาก main `f8d1ff4` วันที่ 2026-12-13 โดยอ่าน source, schema และ type เท่านั้น ไม่เรียก Codex หรือ Claude และไม่อ่านข้อมูลบัญชีของเจ้าของ ผลจาก type บอกว่ารูปแบบรองรับข้อมูลอะไร ไม่รับประกันว่าจะได้รับทุก field ในทุกครั้ง

## Codex app-server 0.169.0

รุ่นที่ Thoth รองรับระบุใน `src-tauri/src/codex/mod.rs:41-42`

- **เหตุการณ์** schema `v2/ItemStartedNotification.json` และ `v2/ItemCompletedNotification.json:1777-1795` รองรับ item ชนิด `contextCompaction` มี `id` และ `type` ไม่มี field ระบุ trigger หรือจำนวน token ก่อนและหลังใน item นี้ จึงยังแยกย่ออัตโนมัติกับสั่งเองจาก item นี้ไม่ได้
- **จำนวน token** `thread/tokenUsage/updated` เป็นสัญญาณแยกต่างหาก อ่าน `last.totalTokens` และ `modelContextWindow` ได้ตาม `src-tauri/src/codex/conversation.rs:28-51` ไม่ใช่คู่ก่อนและหลังที่แนบมากับ compaction item และ schema ยังไม่พิสูจน์ว่ามี update หลังย่อทุกกรณี ต้องตรวจลำดับ event จาก fixture ที่บันทึกโดยได้รับอนุญาต หรือทดสอบกับ server จำลองที่ใช้ source รุ่นเดียวกัน
- **เกณฑ์** source tag [rust-v0.169.0 ของ ModelInfo](https://github.com/openai/codex/blob/rust-v0.169.0/codex-rs/protocol/src/openai_models.rs#L479-L486) และ [auto_compact_token_limit](https://github.com/openai/codex/blob/rust-v0.169.0/codex-rs/protocol/src/openai_models.rs#L568-L589) ตั้งฐานเป็น 90% ของ context window ที่ resolve แล้ว หรือค่าตั้งที่ต่ำกว่านั้น ส่วน [context_window.rs](https://github.com/openai/codex/blob/rust-v0.169.0/codex-rs/core/src/session/context_window.rs#L60-L116) ยังมี scope, buffer, hard cap และเกณฑ์หลัง turn ดังนั้น 90% ไม่ใช่จุดที่รับประกันสำหรับทุกแชต ต้องรู้ model และ config ที่ใช้จริงเพื่อคำนวณ
- **สั่งเอง** `ClientRequest.json:4757-4766,7027-7048` ระบุ `thread/compact/start` พร้อม `threadId` แต่ใน Thoth ยังไม่มีทางเรียก ควรทดสอบลำดับตอบรับและ event ด้วย server จำลองก่อนใช้จริง

## Claude Agent SDK 0.3.309

Thoth ตรึง runtime ที่ `src-tauri/src/runtime/manifest.json:3-5` ตรวจ type ของ [แพ็กเกจ SDK 0.3.309, sdk.d.ts](https://unpkg.com/@anthropic-ai/claude-agent-sdk@0.3.309/sdk.d.ts) ชื่อแพ็กเกจ type ไม่มี suffix ของ binary แพลตฟอร์ม

- **เหตุการณ์** `SDKCompactBoundaryMessage` บรรทัด 3835-3868 เป็น `type: system`, `subtype: compact_boundary`, `compact_metadata.trigger: auto | manual`, `pre_tokens: number` และ `post_tokens?: number` โดย post เป็น optional นอกจากนี้ `SDKStatusMessage` บรรทัด 6171-6179 รองรับ `status: compacting` และ `compact_result?: success | failed` สถานะเริ่มย่อเพียงอย่างเดียวไม่ใช่หลักฐานว่าย่อสำเร็จ
- **ภายใต้ flag ของ Thoth** `text_args` และ `folder_args` ใช้ `--safe-mode`, `--setting-sources ''` และ settings ที่แอปกำหนด ดู `src-tauri/src/engine/claude/protocol.rs:21-31,47-75,104-126` type บรรทัด 9563-9567 มี `autoCompactEnabled` แต่ settings ของ Thoth ไม่ได้ระบุค่านี้ **ไม่ทราบ** ว่า default และ flag ชุดนี้ทำให้ย่ออัตโนมัติเกิดจริงหรือไม่ ต้องอ่าน implementation ของ binary รุ่นเดียวกันหรือทดสอบภายหลังกับบัญชีและโควตาที่ได้รับอนุญาต ห้ามสรุปจากชื่อ flag
- **สั่งเอง** type ระบุ trigger `manual` แต่ยังไม่พบ method สั่ง compact โดยตรงใน `Query` และยังไม่มีหลักฐานว่า `/compact` ผ่าน stream-json และ flag ชุดนี้ใช้ได้ **ไม่ทราบ** วิธีสั่งที่รองรับ ต้องตรวจ implementation หรือทดสอบภายหลังด้วยบัญชีแยกที่ได้รับอนุญาต

## Thoth ในปัจจุบัน

- **Codex live** `src-tauri/src/codex/proc.rs:675-710` ส่งต่อ item activity เพียงบางชนิดและข้าม `contextCompaction` ด้วย default branch ไม่ทำให้ turn ล้มเพียงเพราะ item นี้ วงแหวนได้ usage ผ่าน `codex/adapter.rs:106-120`, `chat/mod.rs:595-599,612-618`, `chat/commands.rs:267` และ `web/src/app/ChatPane.tsx:668,907` หน้าจอต้องมีทั้ง used และ window ที่ถูกต้อง `web/src/features/chat/ContextRing.tsx:10-18,24-30` หากไม่มี update หลังย่อจะไม่มีหลักฐานให้ลดวงแหวนทันที
- **Claude live** หลัง init แล้ว `compact_boundary` กับ `system/status` ไม่ใช่ hook จึงตกไปที่ `Message::Ignore` ใน `src-tauri/src/engine/claude/protocol.rs:286-307,425-430,515` ไม่ใช่ error ในตัว decoder แต่ยังไม่พิสูจน์ว่า runtime ภายใต้ flags จะส่งข้อความนี้จริง ตัว decoder คำนวณ input รวม cache และ output ของ model call โดยส่ง `window: None` ที่ `protocol.rs:433-450` แม้ engine ส่ง `Event::Usage` (`engine/claude/mod.rs:634-643`) ทางส่ง Claude ของแชตข้าม event นี้ใน `chat/claude.rs:774-785` และ `ContextRing.tsx:14-18` ไม่แสดงวงเมื่อไม่มี window ดังนั้น Claude ยังไม่มีวงแหวนที่ลดตามจริงจากเส้นทางนี้

## แชตที่บันทึกและเปิดใหม่

การแสดงบรรทัดย้อนหลังเป็น **การตัดสินใจด้านผลิตภัณฑ์ที่ยังไม่ได้ระบุ** ไม่ควรสรุปว่าเจ้าของสั่งให้แสดงหรือไม่แสดง ควรถาม Lead พร้อมตัวเลือกก่อนออกแบบการเก็บข้อมูล

- **Codex** `v2/ThreadTurnsListResponse.json:1990-2006` อนุญาต `contextCompaction` ใน turn item และ Thoth อ่าน history ด้วย `thread/turns/list` ที่ `codex/threads.rs:383-385` แต่ `history_turn` ข้ามชนิดที่ไม่รู้จักที่บรรทัด 426-443 schema เพียงระบุชนิดที่อาจอยู่ใน history ยังไม่ยืนยันว่าทุก auto compaction ถูกเก็บและคืนหลัง restart ต้องมี fixture จากรุ่น 0.169.0 หรือทดสอบ server จำลอง
- **Claude** SDK type `getSessionMessages` บรรทัด 910-937 ระบุว่าอ่าน JSONL และสามารถขอ system messages รวม compact boundaries ด้วย `includeSystemMessages: true` แต่ยังไม่รับประกันว่าทุก boundary ถูกเก็บใน session จริง Thoth อ่านไฟล์เองที่ `engine/claude/storage.rs:215-229,274-298` และเลือก user/assistant ที่บรรทัด 304-344 โดยข้ามชนิดอื่น ต้องตรวจ fixture จากรุ่นที่ตรึงไว้ก่อนพึ่งการคืนย้อนหลัง

สำหรับทั้งสอง engine การเก็บ event ในข้อมูลของแอปเองอาจจำเป็นหากต้องแสดงย้อนหลังอย่างแน่นอน แต่ต้องป้องกันแสดงซ้ำเมื่อ engine ส่ง history ซ้ำ และต้องรักษาลำดับกับข้อความจริง การยืนยันค่า window ของ Claude ยังเป็นงานแยกที่ต้องมีหลักฐาน ห้ามเดาค่า model window

## สำรวจเพิ่ม: ขนาดบริบท Claude และแผน S19 (2026-12-13)

**การตัดสินใจล่าสุดของเจ้าของแทนข้อสมมติในหัวข้อย้อนหลังข้างบน:** แสดงบรรทัดย่อเฉพาะขณะแชตเปิดอยู่ ไม่คืนย้อนหลังและไม่บันทึก event ลงข้อมูลแอป; Claude ต้องปล่อยวงแหวนพร้อมบรรทัดย่อ ไม่ปล่อยบรรทัดเดี่ยว

หลักฐานต่อไปนี้มาจาก [sdk.d.ts ใน SDK 0.3.309](https://unpkg.com/@anthropic-ai/claude-agent-sdk@0.3.309/sdk.d.ts) และ source ที่ main `23680fd` โดยไม่เรียก engine:

- **Result:** ทั้ง `SDKResultSuccess` และ `SDKResultError` มี `modelUsage: Record<string, ModelUsage>` (บรรทัด 5931-5950, 5995-6067); `ModelUsage.contextWindow: number` อยู่บรรทัด 1467-1480 จึงมีตัวเลขจาก runtime ไม่ต้องตั้งตามชื่อโมเดล แต่ map สะสมหลาย turn และรวม subagent/compaction ไม่รับประกันว่ามีเพียงโมเดลหลักตัวเดียว หรือจับคู่กับ call ล่าสุดได้เสมอ ห้ามเลือกตัวแรกโดยเดา; error/startup อาจมีค่าเป็นศูนย์ ตรวจความถูกต้องก่อนใช้ และยังไม่ทราบว่าค่า window นี้เปลี่ยนตาม policy ที่ใช้อยู่หรือไม่ ต้องยืนยันด้วย fixture ผลลัพธ์จริงที่ได้รับอนุญาต
- **Init:** `SDKSystemMessage` ชนิด `system/init` มี `model: string` (บรรทัด 6190-6211) แต่ type นี้ไม่มี context window; `Query.supportedModels()` คืน `ModelInfo[]` (บรรทัด 3075-3081 และ 1423-1459) ซึ่งไม่มี field ขนาด window เช่นกัน ชื่อโมเดลเพียงอย่างเดียวไม่เพียงพอ
- **Query:** `getContextUsage({detail:'summary'})` มีใน SDK (บรรทัด 3094-3106) คืน `SDKControlGetContextUsageResponse` ที่มี `totalTokens`, `maxTokens`, `rawMaxTokens`, `model` (บรรทัด 4046-4076); summary ใช้ usage ล่าสุดและค่าประมาณในเครื่อง ส่วน full อาจเรียก token-count API ไม่ควรถือว่าเป็นการวัดจริงแน่นอน หรือเรียก full โดยไม่ตรวจผลกระทบ. อีกทาง `SDKAssistantMessage.context_usage` เป็น optional และมีเฉพาะผล `/context` จาก CLI ที่รองรับ (บรรทัด 3744-3749); `SDKContextUsage.raw_max_tokens` คือหน้าต่าง auto-compact ที่ resolve แล้ว ซึ่งอาจเล็กกว่าขีดจำกัดโมเดล (บรรทัด 3873-3897) จึงห้ามเทียบสับสนกับ hard limit
- Thoth ไม่ได้ใช้ JS `Query` โดยตรง: สื่อสารผ่าน stream-json ของ process โดยสร้าง control request เอง (`src-tauri/src/engine/claude/protocol.rs:149-153`, `process.rs:275-307`). Type ภายในระบุ request `get_context_usage` และ `detail` (sdk.d.ts 4035-4043) แต่ **ไม่ทราบ** ว่า binary ที่ติดตั้งและ flags ของ Thoth รับ request และตอบได้ในทุกสถานะหรือไม่ รวมถึงความหมายที่แน่นอนของ `maxTokens` เทียบ `rawMaxTokens` ใน control response; ต้องตรวจ implementation รุ่นนั้นหรือ fixture และภายหลังทดสอบบัญชีแยกที่ได้รับอนุญาต ไม่เรียกจริงในการสำรวจนี้
- **เส้นทางที่ต้องแก้:** decoder รวม input/cache/output ของ model call แล้วส่ง `Message::Usage(ContextUse { used, window: None })` (`engine/claude/protocol.rs:433-450`); result ที่บรรทัด 497-515 อ่านเฉพาะสถานะและข้อความ ไม่อ่าน `modelUsage`. Engine แปลง usage เป็น `Event::Usage` (`engine/claude/mod.rs:642,883`) แต่ `chat/claude.rs:774-785` ทิ้งด้วย `_ => {}`. เพิ่ม callback usage ใน `send_claude_with` และ `send_claude` (บรรทัด 644-666, 696-706) ให้ส่ง `CONTEXT/ContextPayload` พร้อม chat และ turn เหมือนฝั่ง Codex ที่ `chat/commands.rs:267`; ตรวจการปิด/เปลี่ยน turn และไม่ส่ง window ที่ไม่ทราบ. UI รับที่ `web/src/app/ChatPane.tsx:907` และ `ContextRing.tsx:10-18`. ต้องจับคู่ usage กับ window ที่เชื่อถือได้ของ session/model เดียวกัน และกำหนดการ invalidation เมื่อเปลี่ยน model หรือ resume; การส่ง callback อย่างเดียวไม่ทำให้วงแหวนมี window

**แผนแบ่ง PR ตามชั้นและ engine**

1. **Codex:** Rust แปลง `contextCompaction` completed เป็น event แบบชั่วคราว ส่งผ่าน chat พร้อม chat/turn และ UI แสดงบรรทัดเฉพาะขณะเปิด; ใช้ usage/window จริงจาก event เดิม ไม่ประดิษฐ์ค่าหลังย่อ เพิ่ม fixture ทดสอบลำดับและ event ที่ไม่มี usage
2. **Claude:** พิสูจน์แหล่ง window และจับคู่ model ก่อน จากนั้น Rust รับ boundary สำเร็จและ usage/window ส่งผ่าน callback chat ไป UI พร้อมกันใน PR เดียวตามเงื่อนไขเจ้าของ; ทดสอบไม่มี window, model เปลี่ยน, usage มาช้า, event ซ้ำ และ turn เก่า โดยใช้ fixture/fake เท่านั้น หากไม่มีข้อมูลที่ยืนยันได้ให้ซ่อนวงและไม่ปล่อยบรรทัด Claude จนแก้ครบ
3. ทั้งสองทางใช้รูปแบบ UI ร่วมกันได้เมื่อมีสเปก UX/UI; ไม่เพิ่ม persistence หรือ replay และไม่เรียก engine จริงในการทดสอบอัตโนมัติ

## สำรวจเพิ่ม: คำสั่ง /compact และแผน PR ฉบับเจ้าของตัดสิน (2026-12-13)

**การตัดสินใจ:** ใช้แนว A เส้นคั่นจาก `Shared/team/agent-workspace/S19-compaction/` ไม่มีปุ่ม Compact now; ผู้ใช้พิมพ์ `/compact` แทน. Codex ใช้ `thread/compact/start`. Claude เริ่มต้นเป็นไม่รองรับ และแอปต้องดักคำสั่งนี้เสมอ ห้ามส่งเป็นข้อความปกติไป Claude แม้เกิด error หรือสถานะใดก็ตาม. นี่แทนแผน PR ในหัวข้อก่อนหน้า

**หลักฐาน runtime Claude:** ตรวจแพ็กเกจ `@anthropic-ai/claude-agent-sdk-darwin-arm64@0.3.309` ตาม `src-tauri/src/runtime/manifest.json:2-7`; SHA-256 archive `f9617f96503f735c5d6172648d0829aff391bf8d6b6fe3ad4cc3144e7acedbbe`, binary `5eadc0009cdcdbc0d06e58110d7b2baf88ced6088b1c33a60a21217fe410619c` ตรง manifest. อ่าน strings ใน `package/claude` เท่านั้น ไม่ execute:

- พบ command definition `name:"compact"`, `type:"local"`, `supportsNonInteractive:!0`, และ `thinClientDispatch:"post-text"`; พบข้อความ `/compact` และ `compact_boundary`. นี่เป็นหลักฐานว่ามีคำสั่งและระบุรองรับ noninteractive ใน binary แต่ **ยังไม่พิสูจน์** ว่า user message ของ `--input-format stream-json` ภายใต้ flags ของ Thoth จะ dispatch คำสั่งนี้ได้หรือไม่ หรือมีผลเหมือนโหมดอื่น; code ที่เห็นถูก bundle/minify และยังตรวจเส้นทาง dispatch ถึงปลายทางไม่ได้
- ยังไม่พบหลักฐานชัดว่ามี control request สำหรับสั่ง compact โดยเฉพาะ: SDK 0.3.309 `sdk.d.ts` ระบุ `Query` และ request หลายชนิด แต่ type ที่ตรวจและ strings ไม่พิสูจน์ว่าไม่มีวิธีอื่น. **ไม่ทราบ** ทั้งสองทาง ต้องตรวจ implementation ของ binary ที่แยก bundle ได้และ trace การรับ stream-json/dispatch หรือภายหลังใช้ fixture/บัญชีแยกที่ได้รับอนุญาต; ห้ามสรุปจากชื่อ string หรือเรียก engine จริงในงานนี้

**แผน PR ที่เสนอ** (ทุก PR มี fake/fixture และไม่มี engine จริง):

1. **Slash parser แบบ logic ล้วน:** แยก `/compact` และข้อความปกติ รวมช่องว่าง/อาร์กิวเมนต์/คำสั่งไม่รู้จักตามสเปก UX/UI พร้อมเทสต์; เส้นทาง Claude ดักก่อนส่งและแสดงว่าไม่รองรับแม้ error. **ผู้ใช้เห็น:** Claude ไม่ส่ง `/compact` เป็นข้อความสนทนาและได้รับเหตุผลที่เหมาะสม; ไม่มีปุ่มใหม่. ระบุพฤติกรรม Codex ที่ยังไม่ต่อ backend ให้ชัด ไม่แสร้งว่าทำสำเร็จ
2. **Codex backend และการแจ้ง:** เชื่อม parser กับ `thread/compact/start` ที่ Rust, ทดสอบ request/response, failure, busy และ event ด้วย fake server; ส่ง `contextCompaction` completed ผ่าน chat ไป UI เป็นเส้นคั่นแนว A สำหรับแชตที่เปิดอยู่ และใช้ context usage จริงเมื่อได้รับ. **ผู้ใช้เห็น:** พิมพ์ `/compact` เพื่อขอย่อ Codex, เห็นผลผิดพลาดเมื่อทำไม่ได้ และเห็นเส้นคั่นเมื่อย่อสำเร็จ รวมการย่ออัตโนมัติ; วงแหวนอัปเดตเมื่อมี usage ที่เชื่อถือได้
3. **Claude boundary และวงแหวน:** ยืนยันแหล่ง window/การจับคู่ model ก่อน แล้วส่ง event ผ่าน Rust → chat → UI และปล่อยเส้นคั่นพร้อมวงแหวนใน PR เดียว; ทดสอบ model เปลี่ยน, ไม่มี window, usage มาช้า, event ซ้ำและ turn เก่า. **ผู้ใช้เห็น:** เมื่อข้อมูลครบ วงแหวน Claude และเส้นคั่นหลังย่อ; หากพิสูจน์ window ไม่ได้ยังไม่ปล่อยเส้นคั่น Claude และ `/compact` ยังคงไม่รองรับ
4. หากภายหลังพิสูจน์วิธี manual ของ Claude ได้ ค่อยเปิด PR แยกเพิ่ม capability พร้อม fixture/fake และพิจารณาความปลอดภัย. **ผู้ใช้เห็น:** `/compact` ฝั่ง Claude ใช้ได้เฉพาะเมื่อรองรับจริง. ทุก PR รักษากฎไม่เก็บหรือแสดงเส้นคั่นย้อนหลัง

## สำรวจด้วย engine จริง (2026-12-13, งบเจ้าของ: Codex 1 ครั้ง + Claude ไม่เกิน 3 ครั้ง)

สคริปต์: [`s19-codex-compact-probe.py`](s19-codex-compact-probe.py), [`s19-claude-probe.py`](s19-claude-probe.py). ใช้ sign-in เดิมของเจ้าของผ่าน CLI เอง ไม่อ่าน/พิมพ์ credentials หรือข้อมูลบัญชี, ไม่แตะ `~/.codex/config.toml`, `hooks.json`, `~/.claude` (นอกจากโฟลเดอร์ session ของ id ทิ้งขว้างที่สคริปต์สร้างและลบเอง), cwd เป็นโฟลเดอร์ชั่วคราวมีแต่ข้อความตัวอย่าง, ล็อกดิบลบหลังสรุป. สคริปต์มีตัวนับงบแข็ง (Codex 1 / Claude 3) และต้องมี `--run-with-owner-approval`. ใช้งบจริง: **Codex 1 ครั้ง, Claude 2 prompt (มีการเรียกโมเดลจริง 1 ครั้ง ราคา $0.0005)**; Claude เหลือ 1 ครั้ง ไม่ได้ใช้

### A. Codex 0.169.0 `thread/compact/start` (ผลที่ได้คือเส้นทาง *ล้มเหลว*; เส้นทางสำเร็จยังไม่เห็น)

ตั้งค่าเหมือน Thoth (`safe_args`, `thread/start` แบบ `ephemeral:false`), ใส่ข้อความตัวอย่าง 4 รายการด้วย `thread/inject_items` (ไม่เรียกโมเดล) แล้วสั่ง compact 1 ครั้ง ไม่มี `turn/start`. Codex ตอบว่าเกินวงเงินใช้งานของเวิร์กสเปซ (`usage_limit_exceeded`, "spend cap") จึงไม่มีผลย่อสำเร็จ; **ไม่ได้ลองซ้ำ** เพราะงบหมด. ลำดับจริง (เวลาเทียบจุดที่ส่ง request):

| เวลา | ข้อความ |
|---|---|
| +0.006 s | ผลของ request: `{}` (ไม่มี turn id) |
| +0.019 s | `thread/status/changed` แล้ว `turn/started` (status `inProgress`) ทันที |
| +0.026 s | `item/started` ชนิด `contextCompaction` (turn เดียวกัน) |
| +0.949 s | `error` (คีย์ `error, threadId, turnId, willRetry`) และ `thread/status/changed` |
| +0.957 s | `turn/completed` status `failed` (มี `turn.error`) |

ไม่มี `item/completed` และไม่มี `thread/tokenUsage/updated` ในเส้นทางล้มเหลว. `account/updated` มาก่อนหน้านั้นครั้งเดียว (ไม่เกี่ยว compact).

**เทียบกับโค้ด:**
- กฎ 10 วินาที `compaction_not_started` (#216) **ตรงความจริง**: `turn/started` มาใน 19 ms; ผล request ไม่มี turn id ตามที่ #212 สมมติ; ดึง turn id จาก `turn/started` แรกถูกต้อง
- `contextCompaction` ปรากฏเป็น item ของ turn ย่อโดยตรง (ตรงกับ ring/เส้นคั่นของ #212 ที่ตามชนิด item)
- เส้นทางล้มเหลวจบที่ `turn/completed` status `failed` มี error ซึ่ง #212 แปลงเป็น `turn_failed` (`proc.rs` อ่าน `turn.error.codexErrorInfo`); notification `error` ก่อนหน้า (มี `willRetry`) ไม่ถูกใช้และไม่ทำให้ผิด. **ไม่ได้บันทึกค่าตัวอักษรของ `codexErrorInfo`** จึงไม่ยืนยันรูปแบบคำ (camelCase หรือ snake_case)
- **ยังไม่ทราบ (ต้องใช้อีก 1 ครั้งหลังวงเงินคืน):** ลำดับตอนสำเร็จ: มี `item/completed` ไหม, `thread/tokenUsage/updated` มาก่อนหรือหลัง `turn/completed`, และค่าตัวเลขหลังย่อ. ที่ #212 สมมติ (item started/completed → usage → completed) ยังเป็นสมมติ

**ต่อ `compact.ts` เข้า `chat_compact`:** แทนที่ตัว stub `compactCodex(api)` (ตอนนี้คืน `not_ready`) ด้วย `invoke("chat_compact", { chat })` แล้วแปลง error kind: `busy`/`not_open`/`unsupported` → ข้อความ "ไม่พร้อม" ตามสเปก UX/UI; `rpc`/`turn_failed`/`stopped`/`compaction_not_started` → "ล้มเหลว"; เส้นคั่นมาจาก event `chat://compacted` ไม่ใช่จากค่าที่ return. การ error ที่เห็นจริงคือ `turn_failed`

### B. Claude CLI ที่ pin (SDK 0.3.309 = CLI **2.1.309**, sha256 ตรง manifest) ด้วย `text_args` ของ Thoth

ดาวน์โหลด archive จาก URL ใน manifest (117 MB), ตรวจ sha256 ทั้ง archive และ binary ตรง แล้วรันใน sandbox ของ `s15-claude-probe.py`; **หมายเหตุ:** ข้อความในโค้ดและเอกสารก่อนหน้านี้ที่เขียนว่า "pinned CLI 2.1.332" มาจาก `~/.local/bin/claude` ในเครื่อง ไม่ใช่ binary ที่ pin (2.1.309)

| คำถาม | ผลจริง |
|---|---|
| `system/init` มี window ไหม | **ไม่มี** ตัวเลขใดเลย; มี `model`, `slash_commands` (46 ชื่อ รวม `compact`, `clear`, `model`, `config`, `context`, `init`, `mcp`, `goal`, `usage`; **ไม่มี `add-dir`**), `terminal_slash_commands`, tools 0, mcp 0, permissionMode `default` |
| `result.modelUsage` | **มี**: `modelUsage["claude-haiku-5-5"].contextWindow = 1000000`, `maxOutputTokens = 128000` (พร้อม `inputTokens`, `outputTokens`, `cacheCreationInputTokens`, `costUSD`); มาตอนจบ turn เท่านั้น |
| `get_context_usage` (control request `detail:"summary"`) | **ตอบ success ภายใต้ flags ของ Thoth** หลัง turn แรก: `maxTokens = rawMaxTokens = 1000000`, `autoCompactThreshold = 967000`, `totalTokens = 2491` (= input 2 + cache_creation 2489; ไม่รวม output 4), `percentage = 0`; คีย์ `isAutoCompactEnabled`, `autocompactSource`, `categories` (System prompt, Messages, Autocompact buffer, Free space), `model`. ไม่ได้ลองก่อน turn แรก |
| `compact_boundary` | **ไม่ปรากฏ** ในเซสชันสั้น (เห็นเฉพาะ `system/init`, `system/status {requesting}`, `stream_event`, `assistant`, `rate_limit_event`, `result`). ไม่บังคับให้เกิด |
| `--safe-mode` + flags ของ Thoth บล็อกคำสั่งในตัวไหม | **ไม่บล็อก**: `/model claude-haiku-5-5` ถูก**รันเป็นคำสั่งในเครื่อง** ตอบทันที (<1 s) โดย `assistant` ชนิด `<synthetic>` "Set model `Haiku 5.5` session only", `result.success` มี `local_command`, `num_turns 0`, usage เป็นศูนย์ (ไม่เรียกโมเดล), แล้วส่ง `system/init` ใหม่อีกครั้ง |

**ผลต่อโค้ด:**
1. การดัก `/คำสั่ง` ฝั่ง Rust (#216 I26/I27) **จำเป็นจริง**: โดยไม่ดัก คำสั่งในตัวจะทำงานแบบเงียบ ๆ (เปลี่ยนโมเดลของเซสชัน) แทนที่จะส่งเป็นข้อความ. ทดสอบเฉพาะ `/model`; `/compact`, `/clear` ไม่ได้ลอง (อยู่ใน `slash_commands` เหมือนกัน แต่ไม่พิสูจน์ผล)
2. แหล่ง window ที่ใช้ได้: (ก) `result.modelUsage[<model ของ init>].contextWindow` ตอนจบทุก turn (ต้องไม่เอา "ตัวแรกของ map" โดยเดา และไม่รับค่า 0/ไม่มี); (ข) `get_context_usage` ได้ `maxTokens`, `totalTokens` และ `autoCompactThreshold` ได้เมื่อไรก็ได้หลังเริ่ม process (ทดสอบหลัง turn แรก). ค่าจริงของ haiku คือ 1,000,000 จึงห้ามตั้งค่าตามชื่อโมเดล
3. `Event::Usage` ที่ถูกทิ้งที่ `chat/claude.rs` ต้องจับคู่กับ window จาก (ก) หรือ (ข) ของโมเดลเดียวกันก่อนส่งให้วงแหวน; ยังไม่เห็นหลักฐานว่า window เปลี่ยนเมื่อสลับโมเดล (ไม่ได้ลองโมเดลอื่น)
