// S6: Markdown in answers (docs/stories/S6-markdown.md, design/S6-markdown/spec.md). The renderer alone, then in the app.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { readFileSync, readdirSync } from "node:fs";
import { Tokenizer } from "marked";
import { MAX_MARKDOWN, MAX_TABLE_CELLS, MAX_TABLE_COLS, Markdown, plainText, safeUrl } from "./markdown.tsx";
import { COPY_MS } from "./Copy.tsx";
import { T } from "../copy/strings.ts";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
let host: HTMLDivElement;
let opened: string[];
const onOpen = (url: string) => void opened.push(url);

async function show(text: string, streaming = false) {
  await act(async () => root.render(<Markdown text={text} streaming={streaming} onOpen={onOpen} />));
}
const $ = <T extends Element = HTMLElement>(sel: string) => host.querySelector<T>(sel);
const $$ = (sel: string) => [...host.querySelectorAll(sel)];
const tags = () => $$("*").map((e) => e.tagName.toLowerCase());

beforeEach(() => {
  opened = [];
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
});
afterEach(async () => {
  await act(async () => root.unmount());
  host.remove();
  vi.useRealTimers();
});

describe("each supported element", () => {
  test("paragraphs; a single line break stays a line break (breaks, same while streaming and done)", async () => {
    await show("one\ntwo\n\nthree");
    expect($$(".md > p").map((p) => p.innerHTML)).toEqual(["one<br>two", "three"]);
  });

  test("headings: # and ## are h2-sized text, ### to ###### the same size as text (spec)", async () => {
    await show("# A\n## B\n### C\n###### F");
    expect($$(".md > *").map((e) => [e.tagName, e.textContent])).toEqual([["H3", "A"], ["H3", "B"], ["H4", "C"], ["H4", "F"]]);
  });

  test("bold, italic, strikethrough, inline code", async () => {
    await show("**b** *i* ~~s~~ `a < b && c`");
    expect($("strong")!.textContent).toBe("b");
    expect($("em")!.textContent).toBe("i");
    expect($("del")!.textContent).toBe("s");
    expect($("p > code")!.textContent).toBe("a < b && c");
  });

  test("code block with a language: a bar with the language and Copy, the code in pre > code, sideways scroll reachable by Tab", async () => {
    await show("```rust\nfn main() {\n\tlet x = 1;\n}\n```");
    expect($(".code-lang")!.textContent).toBe("rust");
    const copy = $<HTMLButtonElement>("button.code-copy")!;
    expect([copy.getAttribute("aria-label"), copy.title, copy.textContent]).toEqual([T.codeCopy, T.codeCopy, ""]); // an icon (S9)
    expect(copy.querySelector("svg")!.getAttribute("aria-hidden")).toBe("true");
    expect($(".code pre code")!.textContent).toBe("fn main() {\n\tlet x = 1;\n}");
    expect($(".code pre")!.getAttribute("tabindex")).toBe("0");
  });

  test("code block without a language (and an indented one): the bar has Copy only", async () => {
    await show("```\nplain\n```\n\n    indented");
    expect($$(".code-lang")).toHaveLength(0);
    expect($$(".code pre code").map((c) => c.textContent)).toEqual(["plain", "indented"]);
    expect($$("button.code-copy")).toHaveLength(2);
  });

  test("the copy icon copies the raw code, without the language: ✓ and Copied for 1.5 s; a press never takes focus", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const writeText = vi.fn(() => Promise.resolve());
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText } });
    await show("```ts\nconst a = 1 < 2;\n```");
    const copy = () => $<HTMLButtonElement>("button.code-copy")!;
    const down = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
    copy().dispatchEvent(down);
    expect(down.defaultPrevented).toBe(true);
    await act(async () => copy().click());
    expect(writeText).toHaveBeenCalledWith("const a = 1 < 2;");
    expect(copy().dataset.result).toBe("done");
    expect(copy().querySelector(".tip")!.textContent).toBe(T.copy.done);
    expect(copy().querySelector(".tip")!.getAttribute("aria-hidden")).toBe("true");
    expect($(".code [role=status]")!.textContent).toBe(T.copy.done);
    expect(copy().getAttribute("aria-label")).toBe(T.codeCopy); // the name stays; the status line says what happened
    await act(async () => vi.advanceTimersByTime(COPY_MS - 1));
    expect(copy().dataset.result).toBe("done");
    await act(async () => vi.advanceTimersByTime(1));
    expect(copy().dataset.result).toBeUndefined();
    expect(copy().querySelector(".tip")).toBeNull();
    expect($(".code [role=status]")!.textContent).toBe("");
  });

  test("lists: bullets, numbers with their start, nested; task items show [ ] and [x] as text (no checkbox)", async () => {
    await show("3. three\n4. four\n   - inner\n\n- [ ] todo\n- [x] done");
    const ol = $<HTMLOListElement>("ol")!;
    expect(ol.start).toBe(3);
    expect([...ol.children].map((li) => li.firstChild!.textContent)).toEqual(["three", "four"]);
    expect($("ol li ul li")!.textContent).toBe("inner");
    expect($$(".md > ul > li").map((li) => li.textContent)).toEqual(["[ ] todo", "[x] done"]);
    expect($("input")).toBeNull();
  });

  test("quote, rule", async () => {
    await show("> quoted **text**\n\n---\n\nafter");
    expect($("blockquote p strong")!.textContent).toBe("text");
    expect($(".md > hr")).not.toBeNull();
  });

  test("tables: header, alignment, rows, in a box that scrolls sideways", async () => {
    await show("| a | b |\n|:--|--:|\n| 1 | **2** |");
    expect($(".table-wrap > table")).not.toBeNull();
    expect($$("th").map((th) => [th.textContent, (th as HTMLElement).style.textAlign])).toEqual([["a", "left"], ["b", "right"]]);
    expect($$("td").map((td) => td.textContent)).toEqual(["1", "2"]);
    expect($("td strong")).not.toBeNull();
  });

  test("entities in text are decoded as text; in code they stay as typed", async () => {
    await show("a &amp; b &lt;x&gt; &#65; &#x42; &copy; and `&amp;`");
    expect($("p")!.firstChild!.textContent).toBe("a & b <x> A B &copy; and ");
    expect($("p code")!.textContent).toBe("&amp;");
  });

  test("backslash escapes show the character", async () => {
    await show("\\*not italic\\*");
    expect($("p")!.textContent).toBe("*not italic*");
    expect($("em")).toBeNull();
  });
});

describe("links: only http, https and mailto; opened by the app outside the window", () => {
  test("safeUrl: the checked URL is new URL(href).href; anything else is refused", () => {
    expect(safeUrl("https://a.com/x y")).toBe("https://a.com/x%20y");
    expect(safeUrl("HTTP://A.com")).toBe("http://a.com/");
    expect(safeUrl("mailto:a@b.c")).toBe("mailto:a@b.c");
    for (const bad of ["javascript:alert(1)", " JavaScript:alert(1)", "java\tscript:alert(1)", "file:///etc/passwd", "data:text/html,x", "vbscript:x", "tel:123", "ftp://a.com", "example.com", "/relative", "#top", "", "https://"]) {
      expect(safeUrl(bad), bad).toBeNull();
    }
  });

  test("a safe link is an <a> with the full URL as its title; a click opens the same checked URL, never the window", async () => {
    await show("see [the docs](https://v2.tauri.app/ไทย) and <mailto:a@b.c> and https://c.com");
    const thai = "https://v2.tauri.app/%E0%B9%84%E0%B8%97%E0%B8%A2";
    const links = $$("a") as HTMLAnchorElement[];
    expect(links.map((a) => [a.textContent, a.getAttribute("href"), a.title, a.rel])).toEqual([
      ["the docs", thai, thai, "noopener noreferrer"],
      ["mailto:a@b.c", "mailto:a@b.c", "mailto:a@b.c", "noopener noreferrer"],
      ["https://c.com", "https://c.com/", "https://c.com/", "noopener noreferrer"],
    ]);
    const click = new MouseEvent("click", { bubbles: true, cancelable: true });
    await act(async () => links[0].dispatchEvent(click));
    expect(click.defaultPrevented).toBe(true);
    expect(opened).toEqual([thai]);
  });

  test("middle click opens the same URL; the context menu (open in new window, download) is blocked", async () => {
    await show("[x](https://a.com)");
    const a = $("a")!;
    const aux = new MouseEvent("auxclick", { bubbles: true, cancelable: true, button: 1 });
    await act(async () => a.dispatchEvent(aux));
    expect(aux.defaultPrevented).toBe(true);
    expect(opened).toEqual(["https://a.com/"]);
    const menu = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
    await act(async () => a.dispatchEvent(menu));
    expect(menu.defaultPrevented).toBe(true);
    const right = new MouseEvent("auxclick", { bubbles: true, cancelable: true, button: 2 });
    await act(async () => a.dispatchEvent(right));
    expect(opened).toEqual(["https://a.com/"]);
  });

  test("javascript:, file:, data:, links without a scheme: plain text, never a link, nothing opens", async () => {
    await show("[a](javascript:alert(1)) [b](file:///etc/passwd) [c](data:text/html,x) [d](example.com) [e](/x) [f](#top)");
    expect($("a")).toBeNull();
    expect($("p")!.textContent).toBe("a b c d e f");
    expect(opened).toEqual([]);
  });

  test("an image never loads: its alt text is a link to it when the URL is safe, else plain text", async () => {
    await show("![a cat](https://x/cat.png) ![bad](javascript:x)");
    expect($("img")).toBeNull();
    expect($("a")!.textContent).toBe("a cat");
    expect($("a")!.getAttribute("href")).toBe("https://x/cat.png");
    expect($("p")!.textContent).toBe("a cat bad");
  });
});

describe("raw HTML is always text", () => {
  test("script, img onerror, div onclick, iframe, style, svg: shown as typed, no such element in the DOM", async () => {
    const html = [
      "<script>alert(1)</script>",
      "",
      "<div onclick=alert(1)>hi</div>",
      "",
      'inline <img src=x onerror="alert(1)"> and <b>b</b> and <a href="javascript:x">l</a>',
      "",
      "<iframe src=https://evil></iframe>",
      "",
      "<style>body{display:none}</style>",
      "",
      "<svg onload=alert(1)>",
    ].join("\n");
    await show(html);
    expect(tags().filter((t) => !["div", "p", "br"].includes(t))).toEqual([]);
    expect($$("div").every((d) => d.className === "md")).toBe(true);
    expect(host.textContent).toContain("<script>alert(1)</script>");
    expect(host.textContent).toContain('<img src=x onerror="alert(1)">');
    expect(host.textContent).toContain("<svg onload=alert(1)>");
    expect($$("[onclick], [onerror], [onload], [style]")).toHaveLength(0);
  });

  test("HTML inside a link text or a table cell is text too", async () => {
    await show("[<b>x</b>](https://a.com)\n\n| <i>h</i> |\n|---|\n| <u>c</u> |");
    expect($("a")!.textContent).toBe("<b>x</b>");
    expect($("th")!.textContent).toBe("<i>h</i>");
    expect($("td")!.textContent).toBe("<u>c</u>");
    expect($$("b, i, u")).toHaveLength(0);
  });
});

describe("streaming", () => {
  test("an unclosed fence is a growing code block right away: the bar and language, no Copy yet, the mark after the last character", async () => {
    await show("intro\n\n```rust\nfn main() {", true);
    expect($(".code-lang")!.textContent).toBe("rust");
    expect($("button.code-copy")).toBeNull();
    expect($(".code-bar")).not.toBeNull(); // same bar height: Copy appears later without moving the box
    expect($(".code pre code")!.textContent).toBe("fn main() {");
    expect($(".code pre code .mark")).not.toBeNull();
    expect($$(".mark")).toHaveLength(1);
    const box = $(".code");
    await show("intro\n\n```rust\nfn main() {\n}", true);
    expect($(".code")).toBe(box); // the same element grows: no flash
    await show("intro\n\n```rust\nfn main() {\n}\n```", true);
    expect($(".code")).toBe(box);
    expect($("button.code-copy")).not.toBeNull(); // the fence closed
  });

  test("an unclosed fence inside a quote or the last list item has no Copy until it closes (Tester, 5c8204a)", async () => {
    for (const [open, closed] of [
      ["> ```js\n> let a = 1", "> ```js\n> let a = 1\n> ```"],
      ["- item\n\n  ```js\n  let a = 1", "- item\n\n  ```js\n  let a = 1\n  ```"],
      ["- a\n- b\n\n  ```js\n  let a = 1", "- a\n- b\n\n  ```js\n  let a = 1\n  ```"],
    ]) {
      await show(open, true);
      expect($(".code pre code")!.textContent, open).toBe("let a = 1");
      expect($("button.code-copy"), open).toBeNull();
      await show(closed, true);
      expect($("button.code-copy"), closed).not.toBeNull();
    }
    await show("- ```js\n  let a = 1\n- next", true); // an earlier item's fence is finished: it has Copy
    expect($("button.code-copy")).not.toBeNull();
  });

  test("a fence at the end of a finished answer that never closed still gets Copy", async () => {
    await show("```sh\nls", false);
    expect($("button.code-copy")).not.toBeNull();
    expect($(".mark")).toBeNull();
  });

  test("an unclosed ** or ` shows as typed until it closes, in the same paragraph", async () => {
    await show("this is **bol", true);
    const p = $(".md > p");
    expect(p!.textContent).toBe("this is **bol");
    await show("this is **bold**", true);
    expect($(".md > p")).toBe(p);
    expect($("strong")!.textContent).toBe("bold");
  });

  test("the mark sits at the end of the last element: a paragraph, a list item, a table, a quote", async () => {
    await show("a\n\nb", true);
    expect($(".md > p:last-child .mark")).not.toBeNull();
    await show("- x\n- y", true);
    expect($("li:last-child .mark")).not.toBeNull();
    await show("| a |\n|---|\n| 1 |", true);
    expect($("tr:last-child td:last-child .mark")).not.toBeNull();
    await show("> q", true);
    expect($("blockquote .mark")).not.toBeNull();
    await show("---", true);
    expect($(".md > :last-child .mark")).not.toBeNull();
    expect($$(".mark")).toHaveLength(1);
    await show("", true);
    expect($$(".mark")).toHaveLength(1);
  });

  test("a table row still arriving shows; a header without its |---| line is plain text first", async () => {
    await show("| a | b |", true);
    expect($("table")).toBeNull();
    expect($(".md > p")!.textContent).toBe("| a | b |");
    await show("| a | b |\n|---|---|\n| 1", true);
    expect($$("td").map((td) => td.textContent)).toEqual(["1", ""]);
  });

  test("a table over the column or cell cap is plain text, decided before marked pads the rows (Security, 5c8204a)", async () => {
    const table = (cols: number, rows: number) =>
      ["|" + " h |".repeat(cols), "|" + "---|".repeat(cols), ...Array(rows).fill("| x |")].join("\n");
    await show(table(MAX_TABLE_COLS, 2));
    expect($$("th")).toHaveLength(MAX_TABLE_COLS);
    expect($$("td")).toHaveLength(MAX_TABLE_COLS * 2); // short rows are padded to the header: the cost the cap bounds
    await show(table(MAX_TABLE_COLS + 1, 1));
    expect($("table")).toBeNull();
    expect($(".md")!.textContent).toContain("| h | h |");
    const rows = Math.floor(MAX_TABLE_CELLS / 4) - 1; // 4 columns: header + rows = cells
    await show(table(4, rows));
    expect($$("td")).toHaveLength(4 * rows);
    await show(table(4, rows + 1));
    expect($("table")).toBeNull();
    await show("> " + table(MAX_TABLE_COLS + 1, 1).replaceAll("\n", "\n> ")); // the same cap inside a quote
    expect($("table")).toBeNull();
    // one budget per answer (Security, a595b77): small tables that each pass but together go over the cap
    const quarter = Math.floor(MAX_TABLE_CELLS / 4 / 4) - 1; // 4 columns: each table uses at most a quarter
    await show(Array(5).fill(table(4, quarter)).join("\n\n"));
    expect($$("table")).toHaveLength(4); // the fifth is over the answer's budget: shown as typed
    expect($$("td")).toHaveLength(4 * 4 * quarter);
    await show("> " + Array(5).fill(table(4, quarter)).join("\n\n").replaceAll("\n", "\n> ")); // nested tables share it
    expect($$("table")).toHaveLength(4);
    const notATable = ["| a | b |", "|---|---|---|---|", ...Array(Math.floor(MAX_TABLE_CELLS / 4) - 50).fill("| x |")].join("\n");
    await show(notATable + "\n\n" + table(4, quarter)); // header and |---| line disagree: marked builds nothing, so it costs nothing
    expect($$("table")).toHaveLength(1);
    await show(table(4, quarter)); // a new answer (or the next piece of this one) starts with a full budget
    expect($$("table")).toHaveLength(1);
    const spy = vi.spyOn(Tokenizer.prototype, "table");
    await show(table(MAX_TABLE_COLS + 1, 1));
    expect(spy).not.toHaveBeenCalled(); // marked's own table tokenizer (which pads) never runs on it
    spy.mockRestore();
  });

  test("more than MAX_MARKDOWN characters: plain text paragraphs (no Markdown)", async () => {
    const big = "**x** ".repeat(Math.ceil(MAX_MARKDOWN / 6) + 1);
    await show(big, true);
    expect($("strong")).toBeNull();
    expect($(".md > p")!.textContent!.startsWith("**x** **x**")).toBe(true);
    expect($$(".mark")).toHaveLength(1);
  });
});

describe("style and source rules", () => {
  const read = (f: string) => readFileSync(new URL(f, import.meta.url), "utf8");
  const rule = (sel: string) => {
    const m = read("../styles/app.css").match(new RegExp("(?:^|\\n)" + sel.replace(/[.*+?^${}()|[\]\\]/g, "\\$&") + "\\s*\\{([^}]*)\\}"));
    expect(m, sel).not.toBeNull();
    return m![1];
  };

  test("code blocks and tables scroll sideways in their own box; the window never gets wider", () => {
    expect(rule(".code pre")).toMatch(/overflow-x: auto;.*white-space: pre;/);
    expect(rule(".table-wrap")).toMatch(/overflow-x: auto;/);
    expect(rule(".md a")).toMatch(/overflow-wrap: anywhere;/);
    expect(rule(".md :not(pre) > code")).toMatch(/overflow-wrap: anywhere;/);
  });

  test("hidden screen-reader text stays inside the answers' scroll box, so the page itself never scrolls", () => {
    // Real run at 420 px: a .sr span (position: absolute) deep in a long answer had no positioned ancestor in main,
    // so it stretched the page; a wheel scroll then moved the header off and lifted the text box.
    expect(rule(".sr")).toMatch(/position: absolute;/);
    expect(rule("main")).toMatch(/position: relative;/);
  });

  test("no file in web/src builds HTML from a string; the mono font is a token", () => {
    const files = readdirSync("web/src", { recursive: true, encoding: "utf8" }).filter((f) => /\.tsx?$/.test(f) && !f.includes(".test.") && f !== "lib/test/chat-harness.tsx" && f !== "lib/test/chat-search-seeded-kit.tsx");
    expect(files).toContain("ui/markdown.tsx");
    expect(files).toContain("lib/test/chat-schedule.ts");
    expect(files.length).toBeGreaterThan(10);
    for (const f of files) {
      expect(readFileSync(`web/src/${f}`, "utf8"), f).not.toMatch(/dangerouslySetInnerHTML|innerHTML|outerHTML|insertAdjacentHTML|document\.write|marked\.parse|\bparse\(/);
    }
    expect(read("./markdown.tsx")).toMatch(/import \{ Lexer, Tokenizer, type Token, type Tokens \} from "marked";/); // the lexer only, never marked's HTML renderer
    expect(read("../styles/app.css")).not.toMatch(/monospace|Menlo|SF Mono/);
    expect(read("../styles/tokens.css")).toMatch(/--font-mono: ui-monospace, "SF Mono", Menlo, monospace;/);
  });
});

describe("plainText: the answer as the screen shows it, for the reply's Copy and Copy text (S9)", () => {
  test("no Markdown marks; blocks one blank line apart; line breaks kept", () => {
    expect(plainText("# Title\n\nSome **bold**, *em*, ~~del~~ and `code`.\nNext line\n\n---\n\n> quoted")).toBe(
      "Title\n\nSome bold, em, del and code.\nNext line\n\nquoted",
    );
  });

  test("lists one item per line with • or the number from its start; nested items indented; task items as shown", () => {
    expect(plainText("3. three\n4. four\n   - inner\n\n- [ ] todo\n- [x] done")).toBe("3. three\n4. four\n  • inner\n\n• [ ] todo\n• [x] done");
  });

  test("a block ending in \"] \" is not a checkbox: the next block keeps its blank line (Tester, #61)", () => {
    expect(plainText("see [1] \n\nnext")).toBe("see [1] \n\nnext");
    expect(plainText("a `[x] `\n\nnext")).toBe("a [x] \n\nnext");
  });

  test("a link as its text, an image as its alt text; entities decoded as on screen", () => {
    expect(plainText("see [the docs](https://a.b/c) and ![a cat](x.png) &amp; &lt;b&gt;")).toBe("see the docs and a cat & <b>");
  });

  test("code as typed; table cells tab-separated, header first", () => {
    expect(plainText("```js\nlet a = 1 < 2;\n```\n\n| a | b |\n|---|---|\n| 1 | `x` |")).toBe("let a = 1 < 2;\n\na\tb\n1\tx");
  });

  test("raw HTML and an answer too long for Markdown are copied as typed", () => {
    expect(plainText("<b>hi</b>")).toBe("<b>hi</b>");
    const long = `${"a".repeat(MAX_MARKDOWN)} **b**\n\n\nnext`;
    expect(plainText(long)).toBe(`${"a".repeat(MAX_MARKDOWN)} **b**\n\nnext`);
  });
});
