// The window title and the page title both say "agent-workspace" (S1 acceptance criterion)
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const read = (path: string) => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");

test("the only window is titled agent-workspace", () => {
  const conf = JSON.parse(read("src-tauri/tauri.conf.json"));
  assert.deepEqual(conf.app.windows.map((w: { title: string }) => w.title), ["agent-workspace"]);
});

test("the page shows agent-workspace", () => {
  const html = read("web/index.html");
  assert.match(html, /<title>agent-workspace<\/title>/);
  assert.match(html, /<h1>agent-workspace<\/h1>/);
});
