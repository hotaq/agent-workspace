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
