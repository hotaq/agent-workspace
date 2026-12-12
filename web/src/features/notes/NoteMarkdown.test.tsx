// S18 L3 (B9): a note's text. The same Markdown as an answer, and nothing in it can load, run or leave the app by itself.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { MAX_MARKDOWN } from "../../ui/markdown.tsx";
import { NoteMarkdown, type NoteLinks } from "./NoteMarkdown.tsx";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
let host: HTMLDivElement;
let opened: string[];
let made: string[];
let urls: string[];
const IDS: Record<string, string | undefined> = { "test commands": "d", "data model": "e", twin: "x" };
const notes: NoteLinks = {
  resolve: (title) => (title.trim().toLowerCase() === "twin" ? "ambiguous" : IDS[title.trim().toLowerCase()] ?? "missing"),
  onNote: (id) => void opened.push(id),
  onCreate: (title) => void made.push(title),
};

async function show(text: string) {
  await act(async () => root.render(<NoteMarkdown text={text} notes={notes} onOpen={(u) => void urls.push(u)} />));
}
const $ = <T extends Element = HTMLElement>(sel: string) => host.querySelector<T>(sel);
const $$ = (sel: string) => [...host.querySelectorAll<HTMLElement>(sel)];

beforeEach(() => {
  opened = []; made = []; urls = [];
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
});
afterEach(async () => {
  await act(async () => root.unmount());
  host.remove();
});

describe("[[links]] open notes in the app only", () => {
  test("a title that is written opens its note; one that is not says so and offers Create; two with one title offer nothing", async () => {
    await show("See [[Test commands]], [[Checklist v2]] and [[Twin]].");
    const found = $<HTMLButtonElement>("button.wl")!;
    expect(found.textContent).toBe("Test commands");
    await act(async () => found.click());
    expect(opened).toEqual(["d"]);
    expect($$(".wl.missing").map((e) => e.textContent)).toEqual(["Checklist v2", "Twin"]);
    expect($$("button.act").map((b) => b.textContent)).toEqual(["Create"]); // only the missing one, not the ambiguous
    await act(async () => $<HTMLButtonElement>("button.act")!.click());
    expect(made).toEqual(["Checklist v2"]);
  });

  test("[[Title|shown]] shows the words after the bar and [[Title#heading]] opens Title", async () => {
    await show("Run [[Test commands|the tests]] and read [[Data model#Fields]].");
    expect($$("button.wl").map((b) => b.textContent)).toEqual(["the tests", "Data model"]);
    await act(async () => $$("button.wl")[1].click());
    expect(opened).toEqual(["e"]);
  });

  test("a [[link]] in code, or with nothing in it, stays text", async () => {
    await show("`[[Test commands]]` and [[ ]] and\n\n```\n[[Data model]]\n```");
    expect($$(".wl")).toEqual([]);
    expect(host.textContent).toContain("[[Test commands]]");
    expect(host.textContent).toContain("[[Data model]]");
  });
});

describe("B9: what a note cannot do", () => {
  test("a link that runs code is struck through and cannot be clicked: no <a>, no address", async () => {
    await show("[click me](javascript:alert(1)) and [data](data:text/html;base64,PHNjcmlwdD4=) and [f](file:///etc/passwd) and [o](obsidian://open?vault=x)");
    expect($$("a")).toEqual([]);
    expect($$(".unsafe").map((e) => e.textContent)).toEqual(["click me", "data", "f", "o"]);
    expect(host.innerHTML).not.toContain("javascript:");
    expect(host.innerHTML).not.toContain("href");
  });

  test("an image is never loaded: no <img>, the box says which address it was", async () => {
    await show("![diagram](https://img.example.com/diagram.png) ![x](data:image/png;base64,AAAA)");
    expect($$("img, picture, source, video, audio, iframe, object, embed")).toEqual([]);
    expect($$(".blocked")).toHaveLength(2);
    expect($(".blocked")!.textContent).toContain("https://img.example.com/diagram.png");
  });

  test("raw HTML is text: no script, no handler, no style", async () => {
    await show('<script>window.x=1</script>\n\n<img src=x onerror="alert(1)">\n\n<b onclick="y()">bold</b> <style>*{display:none}</style>');
    expect($$("script, img, style, b[onclick], [onclick], [onerror]")).toEqual([]);
    expect(host.textContent).toContain("<script>window.x=1</script>");
    expect(host.textContent).toContain('<img src=x onerror="alert(1)">');
  });

  test("a web link goes to onOpen (which asks first) and the page never follows it by itself", async () => {
    await show("[docs](https://example.com/a?b=1) and [mail](mailto:me@example.com)");
    const a = $$("a");
    expect(a.map((x) => x.textContent)).toEqual(["docs", "mail"]);
    const click = new MouseEvent("click", { bubbles: true, cancelable: true });
    await act(async () => void a[0].dispatchEvent(click));
    expect(click.defaultPrevented).toBe(true);
    expect(urls).toEqual(["https://example.com/a?b=1"]);
  });

  test("a relative link is plain text", async () => {
    await show("[x](../secret.md) and [y](#top)");
    expect($$("a, .unsafe")).toEqual([]);
    expect(host.textContent).toContain("x and y");
  });

  test("a text longer than the cap shows as typed paragraphs, links and all inactive", async () => {
    await show(`[[Test commands]] [a](https://example.com) ${"x".repeat(MAX_MARKDOWN)}`);
    expect($$("a, button")).toEqual([]);
    expect(host.textContent).toContain("[[Test commands]]");
  });
});
