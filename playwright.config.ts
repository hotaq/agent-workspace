import { defineConfig, devices } from "@playwright/test";

// Layout checks in a real engine: the built page (vite build → dist/, served by vite preview) with a fake Tauri bridge.
// WebKit first: it is the engine of the app's WKWebView (macOS) and WebKitGTK (Linux).
// The preview server's port: E2E_PORT, else 4179. Two people (or agents) running the tests at once each set their own,
// e.g. `E2E_PORT=4180 npm run e2e`. A busy port stops the run with a clear error (no silent reuse of someone else's server).
const raw = process.env.E2E_PORT ?? "4179";
const port = Number(raw);
if (!Number.isInteger(port) || port < 1024 || port > 65535) throw new Error(`E2E_PORT must be a port number from 1024 to 65535, got "${raw}"`);
const url = `http://127.0.0.1:${port}`;
// each port builds into its own folder, so runs at the same time never rebuild each other's page (dist/ stays the app's)
const out = `../.e2e-dist/${port}`; // relative to vite's root (web/)

export default defineConfig({
  testDir: "e2e",
  testMatch: "*.e2e.ts",
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  retries: 0,
  reporter: process.env.CI ? [["list"], ["github"]] : "list",
  use: { baseURL: url, trace: "off" },
  projects: [{ name: "webkit", use: { ...devices["Desktop Safari"] } }],
  webServer: {
    command: `npx vite build --logLevel warn --outDir ${out} && npx vite preview --outDir ${out} --host 127.0.0.1 --port ${port} --strictPort`,
    url,
    reuseExistingServer: false,
    timeout: 60_000,
  },
});
