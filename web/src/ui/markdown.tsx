// Markdown in Codex answers (S6, design/S6-markdown/spec.md).
// Safety (Security review of the plan): marked's Lexer only turns the text into tokens; this file alone decides which
// elements and attributes reach the DOM, as React elements. There is no HTML string anywhere: raw HTML tokens and
// tokens this file does not know are shown as text. Links: only http, https and mailto, checked with new URL(), and
// the app opens exactly the checked URL outside the window (the webview never follows a link itself).
import { memo, type ReactNode } from "react";
import { Lexer, Tokenizer, type Token, type Tokens } from "marked";
import { CodeCopy } from "./Copy.tsx";
import { paragraphs } from "../features/chat/chat.ts";
import { BlockedImage, UnsafeLink, WikiLink } from "../features/notes/NotesLook.tsx";

/** Longer answers are shown as plain paragraphs: the lexer runs on every piece while streaming */
export const MAX_MARKDOWN = 100_000;

/** Tables over these caps (columns per table, cells across one answer) are shown as typed: marked pads every row to the header width, one token per cell (Security) */
export const MAX_TABLE_COLS = 30;
export const MAX_TABLE_CELLS = 2_000;

/** Refuses a big table before marked's own table tokenizer builds its cells; the lexer then reads it as a paragraph.
 *  One instance per answer: MAX_TABLE_CELLS is the budget of all its tables together, nested ones included (Security). */
class CappedTokenizer extends Tokenizer {
  private cells = 0;
  override table(src: string) {
    const m = this.rules.block.table.exec(src);
    if (!m) return super.table(src);
    const cols = m[2].split("|").filter((c) => c.trim() !== "").length;
    const rows = m[3]?.trim() ? m[3].trim().split("\n").length : 0;
    const cost = cols * (rows + 1);
    if (cols > MAX_TABLE_COLS || this.cells + cost > MAX_TABLE_CELLS) return undefined;
    const token = super.table(src);
    if (token) this.cells += cost; // only tables marked really built count
    return token;
  }
}

const SCHEMES = new Set(["http:", "https:", "mailto:"]);

/** The URL to show and open, or null: only absolute http, https and mailto URLs, as `new URL(href).href` */
export function safeUrl(href: string): string | null {
  let url: URL;
  try {
    url = new URL(href);
  } catch {
    return null; // relative, or not a URL
  }
  if (!SCHEMES.has(url.protocol)) return null;
  return url.href;
}

const NAMED: Record<string, string> = { amp: "&", lt: "<", gt: ">", quot: '"', apos: "'", nbsp: " " };

/** Decodes the few entities Markdown text commonly has, as text (never through an HTML parser); others stay as typed */
function decode(text: string): string {
  return text.replace(/&(#\d{1,7}|#[xX][0-9a-fA-F]{1,6}|[a-z]+);/g, (all, e: string) => {
    if (e[0] !== "#") return NAMED[e] ?? all;
    const code = e[1] === "x" || e[1] === "X" ? parseInt(e.slice(2), 16) : parseInt(e.slice(1), 10);
    return code > 0 && code <= 0x10ffff && !(code >= 0xd800 && code <= 0xdfff) ? String.fromCodePoint(code) : "�";
  });
}

/** What a note's text may point at (S18 L3, B9): other notes of the app, by title, and nothing else */
export type NoteLinks = {
  /** the id of the one note with this title, or why there is none */
  resolve: (title: string) => string | "missing" | "ambiguous";
  onNote: (id: string) => void;
  onCreate: (title: string) => void;
};

type Ctx = { onOpen: (url: string) => void; notes?: NoteLinks };

/** How note titles and `[[links]]` are compared in Rust (`fold`): NFC, trimmed, lower case */
export const foldTitle = (s: string) => s.trim().normalize("NFC").toLowerCase().normalize("NFC");

const WIKI = /\[\[([^\[\]\n]{1,200}?)\]\]/g;

/** `[[Title]]`, `[[Title|shown]]`, `[[Title#heading]]` in a text, as links to notes in the app. Nothing else is made a link. */
function wiki(text: string, ctx: Ctx, key: number): ReactNode {
  const notes = ctx.notes;
  if (!notes || !text.includes("[[")) return text;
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

/** The text of inline tokens, no marks (an unsafe link shows its words, not its address) */
function words(tokens: Token[] | undefined): string {
  return plainInline(tokens);
}

/** The scheme of a link that is a URL but not one the app opens (`javascript:`, `data:`, `file:` …), else null */
function unsafeScheme(href: string): string | null {
  try {
    const url = new URL(href);
    return SCHEMES.has(url.protocol) ? null : url.protocol;
  } catch {
    return null;
  }
}

/** One answer. Re-renders only when its text or streaming state changes (finished turns never re-parse). */
export const Markdown = memo(function Markdown({ text, streaming, onOpen }: { text: string; streaming: boolean; onOpen: (url: string) => void }) {
  const tokens = lex(text);
  const ctx: Ctx = { onOpen };
  if (!tokens) {
    const paras = paragraphs(text);
    return (
      <div className="md plain">
        {paras.map((p, i) => <p key={i}>{p}{streaming && i === paras.length - 1 && <Mark />}</p>)}
        {streaming && paras.length === 0 && <p><Mark /></p>}
      </div>
    );
  }
  return <div className="md">{blocks(tokens, ctx, streaming, streaming)}</div>;
});

/**
 * A note's text (S18 L3, B9). The same tokens and the same rules as an answer, plus: `[[Title]]` opens that note in the
 * app (or says it is not written); a link that runs code (`javascript:`, `data:` …) is shown struck through and cannot
 * be clicked; an image is never loaded (its address is said); a web link goes to `onOpen` only, which asks first.
 */
export const NoteMarkdown = memo(function NoteMarkdown({ text, notes, onOpen }: { text: string; notes: NoteLinks; onOpen: (url: string) => void }) {
  const tokens = lex(text);
  if (!tokens) return <>{paragraphs(text).map((p, i) => <p key={i}>{p}</p>)}</>;
  return <>{blocks(tokens, { onOpen, notes }, false, false)}</>;
});

function lex(text: string): Token[] | null {
  if (text.length > MAX_MARKDOWN) return null;
  try {
    return new Lexer({ gfm: true, breaks: true, tokenizer: new CappedTokenizer() }).lex(text);
  } catch {
    return null;
  }
}

/**
 * An answer as the screen shows it, as plain text (the reply's Copy and Copy text, S9): no Markdown marks; paragraphs
 * and blocks one blank line apart, list items one per line ("• ", or the number), table cells tab-separated, code as
 * typed, a link as its text. Text the screen shows as typed (too long, raw HTML) is copied as typed.
 */
export function plainText(md: string): string {
  const tokens = lex(md);
  return tokens ? plainBlocks(tokens, "\n\n") : paragraphs(md).join("\n\n");
}

function plainBlocks(tokens: Token[], sep: string): string {
  let out = "";
  let box = false;
  for (const t of tokens) {
    if (t.type === "space" || t.type === "def" || t.type === "hr") continue;
    const text = plainBlock(t);
    // a task item's checkbox goes on the line of its text
    out += out === "" || box ? text : sep + text;
    box = t.type === "checkbox";
  }
  return out;
}

function plainBlock(t: Token): string {
  switch (t.type) {
    case "paragraph":
    case "heading":
      return plainInline((t as Tokens.Paragraph).tokens);
    case "text": {
      const x = t as Tokens.Text;
      return x.tokens ? plainInline(x.tokens) : decode(x.text);
    }
    case "code":
      return (t as Tokens.Code).text;
    case "blockquote":
      return plainBlocks((t as Tokens.Blockquote).tokens, "\n\n");
    case "list": {
      const l = t as Tokens.List;
      const start = l.start === "" ? 1 : Number(l.start);
      return l.items
        .map((item, i) => `${l.ordered ? `${start + i}.` : "•"} ${plainBlocks(item.tokens, "\n").replace(/\n/g, "\n  ")}`)
        .join("\n");
    }
    case "table": {
      const tb = t as Tokens.Table;
      return [tb.header, ...tb.rows].map((row) => row.map((c) => plainInline(c.tokens)).join("\t")).join("\n");
    }
    case "checkbox":
      return (t as Tokens.Checkbox).checked ? "[x] " : "[ ] ";
    default:
      return "raw" in t ? t.raw.replace(/\n+$/, "") : "";
  }
}

function plainInline(tokens: Token[] | undefined): string {
  return (tokens ?? [])
    .map((t) => {
      switch (t.type) {
        case "text": {
          const x = t as Tokens.Text;
          return x.tokens ? plainInline(x.tokens) : decode(x.text);
        }
        case "escape":
        case "codespan":
          return (t as Tokens.Codespan).text;
        case "strong":
        case "em":
        case "del":
        case "link":
          return plainInline((t as Tokens.Strong).tokens);
        case "image":
          return decode((t as Tokens.Image).text);
        case "br":
          return "\n";
        case "checkbox":
          return (t as Tokens.Checkbox).checked ? "[x] " : "[ ] ";
        default:
          return "raw" in t ? t.raw : "";
      }
    })
    .join("");
}

const Mark = () => <span className="mark" aria-hidden="true" />;

/** Block tokens. `mark`: put the stream mark at the end of the last one. `streaming`: the answer is still arriving. */
function blocks(tokens: Token[], ctx: Ctx, mark: boolean, streaming: boolean): ReactNode[] {
  const list = tokens.filter((t) => t.type !== "space" && t.type !== "def");
  const out = list.map((t, i) => block(t, i, ctx, mark && i === list.length - 1, streaming && i === list.length - 1));
  if (mark && list.length === 0) out.push(<p key="mark"><Mark /></p>);
  return out;
}

function block(t: Token, key: number, ctx: Ctx, mark: boolean, last: boolean): ReactNode {
  const m = mark ? <Mark /> : null;
  switch (t.type) {
    case "paragraph":
      return <p key={key}>{inline((t as Tokens.Paragraph).tokens, ctx)}{m}</p>;
    case "text": // a tight list item's text
      return <span key={key}>{inline((t as Tokens.Text).tokens ?? [t], ctx)}{m}</span>;
    case "heading": {
      const h = t as Tokens.Heading;
      const H = h.depth <= 2 ? "h3" : "h4"; // answer headings stay under the app's own titles (spec: 18px at most)
      return <H key={key}>{inline(h.tokens, ctx)}{m}</H>;
    }
    case "code":
      return <CodeBlock key={key} token={t as Tokens.Code} mark={mark} open={last && unclosed(t as Tokens.Code)} />;
    case "blockquote":
      return <blockquote key={key}>{blocks((t as Tokens.Blockquote).tokens, ctx, mark, last)}</blockquote>;
    case "list": {
      const l = t as Tokens.List;
      const items = l.items.map((item, i) => (
        <li key={i}>{blocks(item.tokens, ctx, mark && i === l.items.length - 1, last && i === l.items.length - 1)}</li>
      ));
      return l.ordered ? <ol key={key} start={l.start === "" ? undefined : Number(l.start)}>{items}</ol> : <ul key={key}>{items}</ul>;
    }
    case "table":
      return <Table key={key} t={t as Tokens.Table} ctx={ctx} mark={mark} />;
    case "hr":
      return mark ? <div key={key}><hr /><p><Mark /></p></div> : <hr key={key} />;
    case "checkbox":
      return <span key={key}>{(t as Tokens.Checkbox).checked ? "[x] " : "[ ] "}</span>;
    default: // html and anything else: the text as typed
      return <p key={key}>{"raw" in t ? t.raw.replace(/\n+$/, "") : ""}{m}</p>;
  }
}

/** A fenced code block whose closing fence has not arrived yet */
function unclosed(t: Tokens.Code): boolean {
  const raw = t.raw.replace(/\n+$/, "");
  const open = /^ {0,3}(`{3,}|~{3,})/.exec(raw);
  if (!open) return false; // indented code
  const lines = raw.split("\n");
  if (lines.length < 2) return true;
  const close = /^ {0,3}(`{3,}|~{3,})[ \t]*$/.exec(lines[lines.length - 1]);
  return !(close && close[1][0] === open[1][0] && close[1].length >= open[1].length);
}

function CodeBlock({ token, mark, open }: { token: Tokens.Code; mark: boolean; open: boolean }) {
  const lang = (token.lang ?? "").trim().split(/\s/)[0];
  return (
    <div className="code">
      <div className="code-bar">
        {lang ? <span className="code-lang">{lang}</span> : <span />}
        {!open && <CodeCopy text={token.text} />}
      </div>
      <pre tabIndex={0}>
        <code>{token.text}{mark && <Mark />}</code>
      </pre>
    </div>
  );
}

function Table({ t, ctx, mark }: { t: Tokens.Table; ctx: Ctx; mark: boolean }) {
  const align = (a: "left" | "right" | "center" | null) => (a ? { textAlign: a } : undefined);
  return (
    <div className="table-wrap">
      <table>
        <thead>
          <tr>{t.header.map((c, i) => <th key={i} style={align(c.align)}>{inline(c.tokens, ctx)}</th>)}</tr>
        </thead>
        {t.rows.length > 0 && (
          <tbody>
            {t.rows.map((row, r) => (
              <tr key={r}>
                {row.map((c, i) => (
                  <td key={i} style={align(c.align)}>
                    {inline(c.tokens, ctx)}
                    {mark && r === t.rows.length - 1 && i === row.length - 1 && <Mark />}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        )}
      </table>
      {mark && t.rows.length === 0 && <Mark />}
    </div>
  );
}

function inline(tokens: Token[] | undefined, ctx: Ctx): ReactNode[] {
  return (tokens ?? []).map((t, i) => span(t, i, ctx));
}

function span(t: Token, key: number, ctx: Ctx): ReactNode {
  switch (t.type) {
    case "text": {
      const x = t as Tokens.Text;
      return x.tokens ? <span key={key}>{inline(x.tokens, ctx)}</span> : wiki(decode(x.text), ctx, key);
    }
    case "escape":
      return (t as Tokens.Escape).text;
    case "strong":
      return <strong key={key}>{inline((t as Tokens.Strong).tokens, ctx)}</strong>;
    case "em":
      return <em key={key}>{inline((t as Tokens.Em).tokens, ctx)}</em>;
    case "del":
      return <del key={key}>{inline((t as Tokens.Del).tokens, ctx)}</del>;
    case "codespan":
      return <code key={key}>{(t as Tokens.Codespan).text}</code>;
    case "br":
      return <br key={key} />;
    case "link": {
      const l = t as Tokens.Link;
      if (ctx.notes && unsafeScheme(l.href)) return <UnsafeLink key={key} text={words(l.tokens)} />;
      return <Link key={key} href={l.href} ctx={ctx}>{inline(l.tokens, ctx)}</Link>;
    }
    case "image": {
      const img = t as Tokens.Image;
      // a note's image is never loaded: a box says so, with the address
      if (ctx.notes) return <BlockedImage key={key} src={img.href} />;
      return <Link key={key} href={img.href} ctx={ctx}>{decode(img.text)}</Link>; // never loaded: its alt text, as a link
    }
    case "checkbox":
      return (t as Tokens.Checkbox).checked ? "[x] " : "[ ] ";
    default: // html and anything else: as typed
      return "raw" in t ? t.raw : "";
  }
}

/** A link opens the checked URL outside the app on click or middle click; the webview never follows it */
function Link({ href, ctx, children }: { href: string; ctx: Ctx; children: ReactNode }) {
  const url = safeUrl(href);
  if (url === null) return <>{children}</>;
  const open = (e: React.MouseEvent) => {
    e.preventDefault();
    ctx.onOpen(url);
  };
  return (
    <a
      href={url}
      title={url}
      rel="noopener noreferrer"
      onClick={open}
      onAuxClick={(e) => (e.button === 1 ? open(e) : e.preventDefault())}
      onContextMenu={(e) => e.preventDefault()}
    >
      {children}
    </a>
  );
}
