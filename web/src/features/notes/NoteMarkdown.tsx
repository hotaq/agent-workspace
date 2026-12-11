// A note's text as the page shows it (S18 L3, B9). Part of the lazy Notes chunk: the main bundle does not carry it.
import { memo, type ReactNode } from "react";
import { renderMarkdown, type Extra } from "../../ui/markdown.tsx";
import { BlockedImage, UnsafeLink, WikiLink } from "./NotesLook.tsx";

/** What a note's text may point at: other notes of the app, by title, and nothing else */
export type NoteLinks = {
  /** the id of the one note with this title, or why there is none */
  resolve: (title: string) => string | "missing" | "ambiguous";
  onNote: (id: string) => void;
  onCreate: (title: string) => void;
};

/** How note titles and `[[links]]` are compared in Rust (`fold`): NFC, trimmed, lower case */
export const foldTitle = (s: string) => s.trim().normalize("NFC").toLowerCase().normalize("NFC");

const WIKI = /\[\[([^\[\]\n]{1,200}?)\]\]/g;
const OPENS = new Set(["http:", "https:", "mailto:"]);

/** The scheme of a link that is a URL but not one the app opens (`javascript:`, `data:`, `file:` ...), else null */
export function unsafeScheme(href: string): string | null {
  try {
    const url = new URL(href);
    return OPENS.has(url.protocol) ? null : url.protocol;
  } catch {
    return null;
  }
}

/** `[[Title]]`, `[[Title|shown]]`, `[[Title#heading]]` in a text, as links to notes in the app. Nothing else is made a link. */
function wiki(text: string, notes: NoteLinks, key: number): ReactNode {
  if (!text.includes("[[")) return text;
  const out: ReactNode[] = [];
  let last = 0;
  for (const m of text.matchAll(WIKI)) {
    const [raw, inner] = m;
    const at = m.index ?? 0;
    if (at > last) out.push(text.slice(last, at));
    const bar = inner.indexOf("|");
    const target = inner.split(/[|#]/)[0].trim();
    const shown = (bar >= 0 ? inner.slice(bar + 1) : target).trim() || target;
    last = at + raw.length;
    if (!target) {
      out.push(raw);
      continue;
    }
    const found = notes.resolve(target);
    const k = `${key}-${at}`;
    if (found === "missing") out.push(<WikiLink key={k} title={shown} missing onCreate={() => notes.onCreate(target)} />);
    else if (found === "ambiguous") out.push(<WikiLink key={k} title={shown} missing />);
    else out.push(<WikiLink key={k} title={shown} onOpen={() => notes.onNote(found)} />);
  }
  if (out.length === 0) return text;
  if (last < text.length) out.push(text.slice(last));
  return <span key={key}>{out}</span>;
}

/**
 * A note's text: the same tokens and rules as an answer, plus: `[[Title]]` opens that note in the app (or says it is not
 * written); a link that runs code (`javascript:`, `data:` ...) is shown struck through and cannot be clicked; an image is
 * never loaded (its address is said); a web link goes to `onOpen` only, which asks first.
 */
export const NoteMarkdown = memo(function NoteMarkdown({ text, notes, onOpen }: { text: string; notes: NoteLinks; onOpen: (url: string) => void }) {
  const extra: Extra = {
    text: (t, key) => wiki(t, notes, key),
    link: (href, label, key) => (unsafeScheme(href) ? <UnsafeLink key={key} text={label} /> : null),
    image: (src, key) => <BlockedImage key={key} src={src} />,
  };
  return <>{renderMarkdown(text, onOpen, extra)}</>;
});
