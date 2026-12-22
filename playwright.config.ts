import { defineConfig, devices } from "@playwright/test";

// Layout checks in a real engine: the built page (vite build → dist/, served by vite preview) with a fake Tauri bridge.
// WebKit first: it is the engine of the app's WKWebView (macOS) and WebKitGTK (Linux).
// The preview server's port: E2E_PORT, else 4179. Two people (or agents) running the tests at once each set their own,
// e.g. `E2E_PORT=4180 npm run e2e`. A busy port stops the run with a clear error (no silent reuse of someone else's server).
const raw = process.env.E2E_PORT ?? "4179";
const port = Number(raw);
if (!Number.isInteger(port) || port < 1024 || port > 65535) throw new Error(`E2E_PORT must be a port number from 1024 to 65535, got "${raw}"`);
const url = `http://127.0.0.1:${port}`;
// Each port has its own build folder and its own results folder, so runs at the same time never touch each other's
// files (dist/ stays the app's own build). Vite 8 also refuses a second `vite build`/`vite preview` of the same project
// while one runs (its command lock in node_modules/.vite/lock); here that second one is wanted, on its own port and
// folder, so the lock is bypassed. Two runs on the same port still stop: Playwright finds the port in use first.
// Results go to a folder of their own for each run (port + start time + runner pid): Playwright empties outputDir
// before it checks the port, so a second run on a busy port must not get the first run's folder. The runner always
// makes a new name and never takes one from the shell; its workers (TEST_WORKER_INDEX is set) load this file again
// and get the runner's name from the environment. The name is checked every time, so it stays inside test-results/.
if (process.env.TEST_WORKER_INDEX === undefined) process.env.E2E_RUN = `${port}-${Date.now()}-${process.pid}`;
const run = process.env.E2E_RUN ?? "";
if (!/^\d{4,5}-\d+-\d+$/.test(run)) throw new Error(`E2E_RUN must be <port>-<time>-<pid>, got "${run}"`);
const out = `../.e2e-dist/${port}`; // relative to vite's root (web/)
const flags = "--logLevel warn --bypass-lock";

export default defineConfig({
  testDir: "e2e",
  testMatch: "*.e2e.ts",
  outputDir: `test-results/${run}`,
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  retries: 0,
  reporter: process.env.CI ? [["list"], ["github"]] : "list",
  use: { baseURL: url, trace: "off", video: "retain-on-failure" },
  projects: [
    // TEMPORARY (never merged): only the long-list drag test, 30 times as is and 30 with slowed frames
    { name: "webkit", grep: /a long list scrolls by itself/, repeatEach: 60, grepInvert: /@motion/, use: { ...devices["Desktop Safari"] } },
    { name: "webkit-motion", grep: /@motion/, workers: 1, use: { ...devices["Desktop Safari"], video: { mode: "on", size: { width: 800, height: 460 } } } },
  ],
  webServer: {
    command: `npx vite build ${flags} --outDir ${out} && npx vite preview ${flags} --outDir ${out} --host 127.0.0.1 --port ${port} --strictPort`,
    url,
    reuseExistingServer: false,
    timeout: 60_000,
  },
});
