// @vitest-environment node
// App config: window, CSP, permissions and bundled files (S1 + S4)
import { expect, test } from "vitest";
import { existsSync, readFileSync, readdirSync } from "node:fs";

const read = (path: string) => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");
const conf = JSON.parse(read("src-tauri/tauri.conf.json"));

test("one window titled Thoth (the name shown; the identifier stays, so saved chats stay), opens centered at 1200×800 (owner, S5), no smaller than 420×480; the title bar is the app's own (overlay, S9: the traffic lights over its top row, no title text)", () => {
  expect(conf.app.windows).toEqual([{ title: "Thoth", width: 1200, height: 800, center: true, minWidth: 420, minHeight: 480, titleBarStyle: "Overlay", hiddenTitle: true, trafficLightPosition: { x: 18, y: 22 } }]);
});

test("the page title says Thoth; the app's identifier (its data and chats folder) is unchanged", () => {
  expect(read("web/index.html")).toMatch(/<title>Thoth<\/title>/);
  expect(conf.productName).toBe("Thoth");
  expect(conf.identifier).toBe("dev.hotaq.agentworkspace");
});

test("the CSP is as strict as before", () => {
  expect(conf.app.security.csp).toBe("default-src 'self'");
});

test("bundle config: the app target only (Thoth.app on macOS), and every listed icon file exists", () => {
  expect(conf.bundle.active).toBe(true);
  expect(conf.bundle.targets).toEqual(["app"]);
  expect(conf.bundle.icon).toContain("icons/icon.icns");
  for (const f of conf.bundle.icon) expect(existsSync(new URL(`../src-tauri/${f}`, import.meta.url)), f).toBe(true);
});

test("the webview may listen for events, open http, https and mailto links outside the app (S6, owner approved), and move or zoom the window from its top row (S9 overlay title bar): nothing else", () => {
  const dir = new URL("../src-tauri/capabilities/", import.meta.url);
  expect(readdirSync(dir)).toEqual(["main.json"]);
  const cap = JSON.parse(readFileSync(new URL("main.json", dir), "utf8"));
  expect(cap.windows).toEqual(["main"]);
  expect(cap.permissions).toEqual([
    "core:event:allow-listen",
    "core:event:allow-unlisten",
    "core:window:allow-start-dragging",
    "core:window:allow-internal-toggle-maximize",
    { identifier: "opener:allow-open-url", allow: [{ url: "https://*" }, { url: "http://*" }, { url: "mailto:*" }] },
  ]);
  expect(cap.remote).toBeUndefined();
});

test("the opener plugin is pinned in Rust; the screen calls its command itself (no npm package); marked is pinned", () => {
  expect(read("src-tauri/Cargo.toml")).toMatch(/^tauri-plugin-opener = "=2\.7\.3"/m);
  const pkg = JSON.parse(read("package.json"));
  expect(pkg.dependencies["@tauri-apps/plugin-opener"]).toBeUndefined();
  expect(pkg.dependencies.marked).toBe("18.4.0");
  const lib = read("src-tauri/src/lib.rs");
  // the plugin's own script would open any clicked link; only links the screen checked may open
  expect(lib).toMatch(/\.plugin\(tauri_plugin_opener::Builder::new\(\)\.open_js_links_on_click\(false\)\.build\(\)\)/);
  expect(lib).toMatch(/\.plugin\(stay_on_app_page\(\)\)/);
  expect(lib).not.toMatch(/on_new_window/); // no handler: WebKit opens no new window
});

test("S10: the dialog plugin is pinned and used from Rust only: no npm package, no capability (owner, 2026-12-05)", () => {
  expect(read("src-tauri/Cargo.toml")).toMatch(/^tauri-plugin-dialog = "=2\.9\.0"/m);
  expect(JSON.parse(read("package.json")).dependencies["@tauri-apps/plugin-dialog"]).toBeUndefined();
  expect(read("src-tauri/capabilities/main.json")).not.toMatch(/dialog/);
  expect(read("src-tauri/src/chat/commands.rs")).toMatch(/fn chat_choose_folder[\s\S]*blocking_pick_folder\(\)[\s\S]*chats\.chosen_folder\(path\)/);
});

test("each bundled font ships with its license, and only those fonts", () => {
  expect(readdirSync(new URL("../web/src/styles/fonts/", import.meta.url)).sort()).toEqual(["NotoSansThai-subset.woff2", "Oswald-subset.woff2"]);
  for (const name of ["NotoSansThai", "Oswald"]) {
    expect(read(`web/public/licenses/OFL-${name}.txt`)).toMatch(/SIL OPEN FONT LICENSE Version 1\.1/);
  }
});
