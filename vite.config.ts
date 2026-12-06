import { defineConfig } from "vitest/config";

// Screens live in web/; the build goes to dist/ (tauri.conf.json frontendDist). No plugins: Vite compiles TSX itself.
export default defineConfig({
  root: "web",
  build: {
    outDir: "../dist",
    emptyOutDir: true,
    assetsInlineLimit: 0, // fonts and icons as files: the CSP allows only 'self', no data: URLs
  },
  test: {
    root: ".",
    environment: "happy-dom",
    include: ["web/src/**/*.test.{ts,tsx}", "tests/*.test.ts"],
  },
});
