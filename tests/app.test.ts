// @vitest-environment node
// App config: window, CSP, permissions and bundled files (S1 + S4)
import { expect, test } from "vitest";
import { existsSync, readFileSync, readdirSync } from "node:fs";

const read = (path: string) => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");
const conf = JSON.parse(read("src-tauri/tauri.conf.json"));

test("one window titled agent-workspace, 800×600, no smaller than 420×480", () => {
  expect(conf.app.windows).toEqual([{ title: "agent-workspace", width: 800, height: 600, minWidth: 420, minHeight: 480 }]);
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

test("the bundled font ships with its license", () => {
  for (const f of ["web/src/fonts/IBMPlexSansThaiLooped-Regular.woff2", "web/src/fonts/IBMPlexSansThaiLooped-SemiBold.woff2"]) {
    expect(existsSync(new URL(`../${f}`, import.meta.url)), f).toBe(true);
  }
  expect(read("web/public/licenses/OFL-IBMPlexSansThaiLooped.txt")).toMatch(/SIL OPEN FONT LICENSE Version 1\.1/);
});
