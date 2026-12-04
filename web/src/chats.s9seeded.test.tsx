// S9 seeded: random typing and clearing mixed with S8 events (docs/stories/S9-search.md).
// Its own file so the test runner runs it beside the other chat list tests (S9: the test time).
import { act } from "react";
import { describe, expect, test } from "vitest";
import { NEW_ROW } from "./Chats.tsx";
import { type ChatRow } from "./chat.ts";
import { random, round } from "./s8schedule.ts";
import { FAILED_NOTE, LOADING_NOTE } from "./search.ts";
import { T } from "./copy.ts";
import { NO_MATCH, RUNS, apply, click, dom, fakeHub, field, fieldOf, key, mountShell, notes, pending, roots, row, savedShown, statusOf, typeIn, view, withOpens, type Env, useHarness } from "./chats.test.kit.tsx";

useHarness();

describe("S9 seeded: random typing and clearing mixed with S8 events", () => {
  /** Older chats, on pages 1–3 of the plain list: page 1 has the round's chats and EXTRA[0..10] */
  const EXTRA = Array.from({ length: 70 }, (_, i) => row(`x${i}`, 3 + (i % 5), ["chat-1 notes", "Apple pie", "แกงเขียวหวาน", "CHAT-0 again", "", "plain"][i % 6] + (i % 6 === 4 ? "" : ` ${i}`)));
  const PAGES: Record<string, { chats: ChatRow[]; next: string | null }> = { p1: { chats: EXTRA.slice(10, 60), next: "p2" }, p2: { chats: EXTRA.slice(60), next: null } };
  const WORDS = ["c", "chat-1", "CHAT", " hat-2 ", "apple", "แกง", T.list.untitled, "zz", "-", "6", ""];
  const shownTitleOf = (title: string) => title || T.list.untitled;
  const hit = (title: string, q: string) => q.trim() === "" || title.toLocaleLowerCase().includes(q.trim().toLocaleLowerCase());

  async function twin(chats: string[]): Promise<Env> {
    const hub = fakeHub();
    const host = await mountShell(hub);
    await hub.resolve("chat_list", undefined, { chats: [...chats.map((c) => row(c)), ...EXTRA.slice(0, 10)], next: "p1" });
    await hub.resolve("chat_new");
    await click(dom(host).rowOf(chats[0]));
    return { hub, host, solo: null, typed: new Map(), log: [], n: new Map() };
  }

  test(`${RUNS} rounds: the rows shown are the matching subset of the full list, marks unchanged, no chat changes, Esc never stops`, async () => {
    const seen = { loading: 0, no_match: 0, failed: 0, found: 0, filtered: 0 };
    for (let run = 0; run < RUNS; run++) {
      const { seed, chats, order: mixed } = round(20261204 + run);
      const order = withOpens(mixed, chats);
      const r = random(seed ^ 0x59);
      const why = (n: number, extra = "") => `seed ${seed}, step ${n} ${JSON.stringify(order[n] ?? null)} ${extra}`;
      const plain = await twin(chats); // the same window, never searched
      const env = await twin(chats);
      const open = () => fieldOf(env.host);
      let q = "";
      let failed = false;
      let served = 10; // EXTRA rows the searched window has
      let lastAll = false;
      for (const [n, step] of order.entries()) {
        // the owner clears the search when the row they want is hidden by it
        if (step.kind === "switch" && dom(plain.host).rowOf(step.to) && !dom(env.host).rowOf(step.to)) {
          await click(env.host.querySelector("nav .search button.clear")); // × turns the bar back
          q = "";
          failed = false;
        }
        await apply(plain, step, chats);
        await apply(env, step, chats);
        // 0–2 search actions after each step
        for (let k = Math.floor(r() * 3); k > 0; k--) {
          const pick = r();
          const page = env.hub.pending.find((p) => p.cmd === "chat_list");
          if (pick < 0.35) {
            q = WORDS[Math.floor(r() * WORDS.length)];
            await typeIn(await field(env.host), q); // opens the field from 🔍 first if the bar is back
          } else if (pick < 0.45 && open()) {
            await key(open()!, { key: "Escape" }); // clears the text, or turns the empty field back into the bar
            q = "";
          } else if (pick < 0.5 && open()) {
            await click(env.host.querySelector("nav .search button.clear"));
            q = "";
          } else if (pick < 0.55) {
            await key(window, { key: "f", metaKey: true });
            expect(document.activeElement, why(n, "⌘F")).toBe(open());
            // both windows share this page's keys: the plain one turns its empty field back (it never searches)
            const px = plain.host.querySelector("nav .search button.clear");
            if (px) await click(px);
          } else if (pick < 0.6 && open()) {
            await key(open()!, { key: "ArrowDown" });
          } else if (pick < 0.8 && page) {
            const cursor = String(page.args.cursor);
            await env.hub.resolve("chat_list", undefined, PAGES[cursor]);
            served += PAGES[cursor].chats.length;
          } else if (pick < 0.9 && page) {
            await env.hub.reject("chat_list", undefined, "timeout");
            failed = q.trim() !== ""; // a cleared search's page failing: the next search asks again
          } else if (failed) {
            const retry = env.host.querySelector<HTMLButtonElement>("nav [role=alert] button.act");
            if (retry) {
              await click(retry);
              failed = false;
            }
          }
          if (q === "") failed = false;
        }
        const ctx = `q=${JSON.stringify(q)} served=${served} failed=${failed}`;
        // nothing in any chat changes, and Esc in the field never sent a Stop
        for (const c of chats) expect(view(env, c), why(n, `chat ${c} ${ctx}`)).toBe(view(plain, c));
        expect(env.hub.count("chat_stop"), why(n, ctx)).toBe(plain.hub.count("chat_stop"));
        // rows: the matching subset, in order, of the full list (the plain one plus the pages the search loaded)
        const full = [...savedShown(plain.host), ...EXTRA.slice(10, served).map((x) => shownTitleOf(x.title))];
        expect(savedShown(env.host), why(n, ctx)).toEqual(full.filter((t) => hit(t!, q)));
        // the bottom bar: the field, or the ✎ row as on the plain list (current, working, marks)
        const fresh = (h: HTMLElement) => h.querySelector("nav .new-row")?.outerHTML ?? null;
        if (open()) expect(fresh(env.host), why(n, ctx)).toBeNull();
        else expect(fresh(env.host), why(n, `the ✎ row ${ctx}`)).toBe(fresh(plain.host));
        expect(q === "" || open() !== null, why(n, `text with the field closed ${ctx}`)).toBe(true);
        for (const s of env.host.querySelectorAll("nav section")) expect(s.querySelectorAll("button.row").length, why(n, "an empty heading")).toBeGreaterThan(0);
        // marks and ■ Working: as on the plain list, on the rows that match
        const metaOf = (h: HTMLElement) => new Map([...h.querySelectorAll("nav section button.row")].map((b) => [b.querySelector(".title")!.textContent, b.querySelector(".end")?.textContent ?? ""]));
        const plainMeta = metaOf(plain.host);
        for (const [t, m] of metaOf(env.host)) if (chats.includes(t!)) expect(m, why(n, `meta of ${t} ${ctx}`)).toBe(plainMeta.get(t));
        expect(dom(env.host).marks(), why(n, `marks ${ctx}`)).toEqual(dom(plain.host).marks().filter((m) => (m.startsWith(`${NEW_ROW}:`) ? !open() : hit(m.slice(0, m.lastIndexOf(":")), q))));
        // the lines and the status
        const all = served === 70;
        const shown = savedShown(env.host).length;
        const on = q.trim() !== "";
        const want = !on ? [] : failed ? [FAILED_NOTE + T.error.retry] : shown > 0 ? [] : all ? [T.search.noMatch(q)] : [LOADING_NOTE];
        expect(notes(env.host), why(n, ctx)).toEqual(want);
        expect(statusOf(env.host), why(n, ctx)).toBe(on && all && !failed ? (shown > 0 ? T.search.found(shown) : T.search.noMatch(q)) : "");
        if (on && !all && !failed) expect(env.host.querySelector("nav")!.textContent, why(n, ctx)).not.toContain(NO_MATCH);
        // a page is on its way exactly while searching with pages left and no failure (one at a time)
        expect(pending(env.hub).length, why(n, ctx)).toBe(on && !all && !failed ? 1 : env.hub.pending.some((p) => p.cmd === "chat_list") ? 1 : 0);
        if (on) {
          seen.filtered++;
          if (want[0] === LOADING_NOTE) seen.loading++;
          else if (want[0] === FAILED_NOTE + T.error.retry) seen.failed++;
          else if (want.length === 1) seen.no_match++;
          else if (all) seen.found++;
        }
        lastAll = all;
      }
      void lastAll;
      for (const { root, host } of roots.splice(0)) {
        await act(async () => root.unmount());
        host.remove();
      }
    }
    if (RUNS >= 250) for (const [k, v] of Object.entries(seen)) expect(v, `coverage of ${k}`).toBeGreaterThan(RUNS / 5);
  }, 600_000);
});
