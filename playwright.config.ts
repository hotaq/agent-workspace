import { defineConfig, devices } from "@playwright/test";

// Layout checks in a real engine: the built page (vite build → dist/, served by vite preview) with a fake Tauri bridge.
// WebKit first: it is the engine of the app's WKWebView (macOS) and WebKitGTK (Linux).
export default defineConfig({
  testDir: "e2e",
  testMatch: "*.e2e.ts",
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  retries: 0,
  reporter: process.env.CI ? [["list"], ["github"]] : "list",
  use: { baseURL: "http://127.0.0.1:4179", trace: "off" },
  projects: [{ name: "webkit", use: { ...devices["Desktop Safari"] } }],
  webServer: {
    command: "npx vite build --logLevel warn && npx vite preview --host 127.0.0.1 --port 4179 --strictPort",
    url: "http://127.0.0.1:4179",
    reuseExistingServer: false,
    timeout: 60_000,
  },
});
