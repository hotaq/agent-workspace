/** The app's settings file (Rust: settings.rs), read once before the first paint so the screen never flickers. */
export type Settings = { sidebarOpen: boolean };
export const SETTINGS_DEFAULT: Settings = { sidebarOpen: true };

/** Wrong type, a failed read or a slow answer (`ms`) all give the default: the settings must never hold the app back. */
export async function loadSettings(invoke: (cmd: string) => Promise<unknown>, ms = 400): Promise<Settings> {
  let timer: number | undefined;
  const wait = new Promise<undefined>((done) => (timer = window.setTimeout(done, ms)));
  const got = await Promise.race([Promise.resolve().then(() => invoke("settings_get")).catch(() => undefined), wait]);
  window.clearTimeout(timer);
  const open = (got as { sidebarOpen?: unknown } | null | undefined)?.sidebarOpen;
  return { sidebarOpen: open === false ? false : true };
}
