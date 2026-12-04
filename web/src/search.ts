// S9: searching the saved chats by name. Logic only, no markup: what the list shows for a search, which line goes
// under it, and what the status line says (docs/stories/S9-search.md "What it searches", "Behaviour"). The look
// (where the field sits, icons) may change with the owner's mock; nothing here depends on it.
import type { ChatRow } from "./chat.ts";

/** The title a row shows: what a search matches (one line; S8 rows show "แชต" for an empty one) */
export const shownTitle = (r: ChatRow) => r.title || "แชต";

/** The search text as matched: trimmed, lower case (Thai as typed, no tone-mark or vowel folding) */
export const searchKey = (q: string) => q.trim().toLocaleLowerCase();

/** Does a title match the key (a substring, case-insensitive)? Every title matches the empty key. */
export const matches = (title: string, key: string) => key === "" || title.toLocaleLowerCase().includes(key);

/**
 * Where loading the rest of the list stands:
 * - `more`: pages are left (or one is on its way)
 * - `all`: every page is loaded
 * - `failed`: loading the rest failed; ลองอีกครั้ง tries again
 */
export type Paging = "more" | "all" | "failed";

/** The line under the rows while a search is open */
export type Note = "loading" | "no_match" | "failed" | null;

export type SearchView = {
  /** A search is open (the field has more than spaces) */
  on: boolean;
  /** The rows shown, in list order */
  rows: ChatRow[];
  note: Note;
  /** The `role=status` text: said once every page is loaded, never while pages still come */
  status: string;
};

export const LOADING_NOTE = "กำลังค้นแชตก่อนหน้านี้";
export const FAILED_NOTE = "ค้นแชตก่อนหน้านี้ไม่ได้ ที่เห็นคือแชตที่โหลดไว้แล้ว";
export const noMatchNote = (q: string) => `ไม่พบแชตที่ชื่อมี “${q.trim()}”`;
export const foundStatus = (n: number) => `พบ ${n} แชต`;

/** What the list shows for search text `q` over the rows loaded so far */
export function searchView(rows: ChatRow[], q: string, paging: Paging): SearchView {
  const key = searchKey(q);
  if (key === "") return { on: false, rows, note: null, status: "" };
  const shown = rows.filter((r) => matches(shownTitle(r), key));
  // never "ไม่พบ" before every page is loaded: "กำลังค้น" while nothing matched yet, the fail line once loading failed
  const note: Note = paging === "failed" ? "failed" : shown.length > 0 ? null : paging === "all" ? "no_match" : "loading";
  const status = paging !== "all" ? "" : shown.length > 0 ? foundStatus(shown.length) : noMatchNote(q);
  return { on: true, rows: shown, note, status };
}

/** Should the screen ask for the next page now: a search is open, pages are left, and none is on its way */
export const wantsPage = (q: string, next: string | null, paging: Paging, busy: boolean) => searchKey(q) !== "" && next !== null && paging === "more" && !busy;

/** What a key in the search field does (⌘F there selects its text; the rest is ordinary typing) */
export type FieldKey = "clear" | "leave" | "open_first" | "to_first" | "select" | null;
export function fieldKey(e: { key: string; metaKey: boolean; ctrlKey: boolean; altKey: boolean; shiftKey: boolean; isComposing?: boolean }, q: string): FieldKey {
  if (e.isComposing) return null; // a Thai or other input method is still composing: its Enter or Esc is its own
  const mod = e.metaKey || e.ctrlKey;
  if (mod && !e.altKey && !e.shiftKey && (e.key === "f" || e.key === "F")) return "select";
  if (mod || e.altKey) return null;
  if (e.key === "Escape") return q !== "" ? "clear" : "leave";
  if (e.key === "Enter" && !e.shiftKey) return "open_first";
  if (e.key === "ArrowDown" && !e.shiftKey) return "to_first";
  return null;
}
