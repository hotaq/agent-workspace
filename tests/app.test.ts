// @vitest-environment node
// App config: window, CSP, permissions and bundled files (S1 + S4)
import { expect, test } from "vitest";
import { readFileSync, readdirSync } from "node:fs";

const read = (path: string) => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");
const conf = JSON.parse(read("src-tauri/tauri.conf.json"));

test("one window titled agent-workspace, opens centered at 1200×800 (owner, S5), no smaller than 420×480", () => {
  expect(conf.app.windows).toEqual([{ title: "agent-workspace", width: 1200, height: 800, center: true, minWidth: 420, minHeight: 480 }]);
});

test("the page title says agent-workspace", () => {
  expect(read("web/index.html")).toMatch(/<title>agent-workspace<\/title>/);
});

test("the CSP is as strict as before", () => {
  expect(conf.app.security.csp).toBe("default-src 'self'");
});

test("the webview may only listen for events: no other permission", () => {
  const dir = new URL("../src-tauri/capabilities/", import.meta.url);
  expect(readdirSync(dir)).toEqual(["main.json"]);
  const cap = JSON.parse(readFileSync(new URL("main.json", dir), "utf8"));
  expect(cap.windows).toEqual(["main"]);
  expect(cap.permissions).toEqual(["core:event:allow-listen", "core:event:allow-unlisten"]);
  expect(cap.remote).toBeUndefined();
});

test("each bundled font ships with its license, and only those fonts", () => {
  expect(readdirSync(new URL("../web/src/fonts/", import.meta.url)).sort()).toEqual(["NotoSansThai-subset.woff2", "Oswald-subset.woff2"]);
  for (const name of ["NotoSansThai", "Oswald"]) {
    expect(read(`web/public/licenses/OFL-${name}.txt`)).toMatch(/SIL OPEN FONT LICENSE Version 1\.1/);
  }
});
