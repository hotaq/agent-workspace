// S9: the overlay title bar. On macOS the app runs with the window's own title bar hidden (tauri.conf.json:
// titleBarStyle Overlay, hiddenTitle): the traffic lights sit over the app's top row, which the app draws and which
// moves the window (data-tauri-drag-region). In a browser (tests, e2e, vite) there are no traffic lights: no room is kept.

/** The app runs in Tauri on macOS: its top row keeps room for the traffic lights */
export function overlayTitlebar(win: { navigator: { userAgent: string }; __TAURI_INTERNALS__?: unknown }): boolean {
  return "__TAURI_INTERNALS__" in win && /Mac OS X|Macintosh/.test(win.navigator.userAgent);
}

/** The attribute that drags the window: on the whole subtree (buttons and fields in it still work, Tauri's drag.js) */
export const DRAG = { "data-tauri-drag-region": "deep" } as const;
/** Inside a drag region: a press here never moves the window (such as text that can be selected) */
export const NO_DRAG = { "data-tauri-drag-region": "false" } as const;
