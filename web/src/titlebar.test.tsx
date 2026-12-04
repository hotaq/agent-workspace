// S9 overlay title bar: room for the traffic lights only in the macOS app
import { expect, test } from "vitest";
import { overlayTitlebar } from "./titlebar.ts";

const MAC = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)";
test("only in Tauri on macOS", () => {
  expect(overlayTitlebar({ navigator: { userAgent: MAC }, __TAURI_INTERNALS__: {} })).toBe(true);
  expect(overlayTitlebar({ navigator: { userAgent: MAC } })).toBe(false); // a browser (vite, tests)
  expect(overlayTitlebar({ navigator: { userAgent: "Mozilla/5.0 (X11; Linux x86_64)" }, __TAURI_INTERNALS__: {} })).toBe(false);
  expect(overlayTitlebar({ navigator: { userAgent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64)" }, __TAURI_INTERNALS__: {} })).toBe(false);
});
