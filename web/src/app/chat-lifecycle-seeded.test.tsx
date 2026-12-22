// S8 seeded orders on the screen, and the seeded check that the cap never drops a new chat Codex has not saved (docs/stories/S8-saved-chats.md "Seeded test").
// Its own file so the test runner runs it beside the other chat list tests (S9: the test time).
import { act } from "react";
import { describe, expect, test } from "vitest";
import { MAX_PANES } from "./Chats.tsx";
import { NEW_ROW } from "../lib/test/chat-harness.tsx";
import { marksAtEnd, project, random, round } from "../lib/test/chat-schedule.ts";
import { T } from "../copy/strings.ts";
import { RUNS, apply, at, click, dom, envFor, fakeHub, idleOnScreen, key, mountShell, quietOnScreen, roots, row, send, setNarrow, shell, type, view, withOpens, type Env, useHarness } from "../lib/test/chat-harness.tsx";

useHarness();

describe("a new chat Codex has not saved is never dropped by the cap (Security, #53 final round)", () => {
  const others = ["c1", "c2", "c3", "c4", "c5", "c6"];
  /** The ✎ New chat row: the new chat Codex has not saved (S9: one at a time, no temporary rows) */
  const tempRow = (host: HTMLElement) => dom(host).newRow();

  test("new chat → Stop before Codex took it (not_sent) → open 6 other chats → back: the message and the draft are in the box", async () => {
    const { hub, host, rowOf, boxOf } = await shell(others.map((c) => row(c)));
    await send(boxOf(), "first question");
    await key(window, { key: "Escape" });
    await hub.reject("chat_send", "made-1", "not_sent");
    await type(boxOf(), `${boxOf().value}\n\nand a draft`);
    expect(dom(host).rowsShown().map((b) => b.querySelector(".title")!.textContent)).toEqual(others); // no history row
    for (const c of others) {
      await click(rowOf(c));
      await hub.resolve("chat_open", c);
    }
    expect(dom(host).pane("made-1")).not.toBeNull(); // still there, while hidden
    expect(tempRow(host)!.getAttribute("aria-current")).toBeNull();
    await click(tempRow(host));
    expect(boxOf().value).toBe("first question\n\nand a draft");
    expect(hub.calls.filter(([c, x]) => c === "chat_open" && x?.chat === "made-1")).toEqual([]); // never opened from Codex
    // the next send goes out in the same chat; once Codex takes it, it gets its row
    await send(boxOf(), boxOf().value);
    await hub.piece({ chat: "made-1", turn: 2, item: "m1", text: "ok" });
    expect(dom(host).rowsShown()[0].querySelector(".title")!.textContent).toBe("first question");
  });

  test("a new chat's first send fails with process_died while hidden: ■ Failed on the ✎ row, and the dot and label on the list button", async () => {
    const { hub, host, rowOf, boxOf, marks, pane, $ } = await shell([row("b")]);
    await send(boxOf(), "lost question");
    await click(rowOf("b"));
    await hub.resolve("chat_open", "b");
    await hub.reject("chat_send", "made-1", "process_died");
    expect(marks()).toEqual([`${NEW_ROW}:■`]);
    expect(boxOf("made-1").value).toBe("lost question");
    await key(window, { key: "\\", metaKey: true });
    expect($("nav")).toBeNull();
    expect(pane()!.querySelector("header .list-toggle .dot")).not.toBeNull();
    expect(pane()!.querySelector("header .list-toggle")!.getAttribute("aria-label")).toBe(T.list.toggle + T.list.marksError);
    await key(window, { key: "\\", metaKey: true });
    await click(tempRow(host));
    expect(marks()).toEqual([]); // seen
    expect(boxOf().value).toBe("lost question");
  });

  test("the open ✎ row, after not_sent, in the drawer: picking it closes the drawer and stays in that chat", async () => {
    setNarrow(true);
    const { hub, host, $, boxOf } = await shell([row("b")]);
    await send(boxOf(), "first question");
    await key(boxOf(), { key: "Escape" });
    await hub.reject("chat_send", "made-1", "not_sent");
    await click($("header .list-toggle"));
    await click(tempRow(host));
    expect($("nav")).toBeNull();
    expect(hub.count("chat_new")).toBe(1); // no other new chat
    expect(boxOf().value).toBe("first question");
  });

  for (const when of ["after not_sent", "while its send waits"] as const) {
    test(`the open ✎ row ${when}, list shown: picking it changes nothing`, async () => {
      const { hub, host, boxOf, pane } = await shell([row("b")]);
      await send(boxOf(), "first question");
      if (when === "after not_sent") {
        await key(window, { key: "Escape" });
        await hub.reject("chat_send", "made-1", "not_sent");
      }
      const before = pane()!.innerHTML;
      await click(tempRow(host));
      expect(hub.count("chat_new")).toBe(1); // no other new chat
      expect(dom(host).rowsShown().map((b) => b.querySelector(".title")!.textContent)).toEqual(["b"]);
      expect(tempRow(host)!.getAttribute("aria-current")).toBe("true");
      expect(pane()!.getAttribute("data-chat")).toBe("made-1");
      await key(tempRow(host)!, { key: "Escape" }); // the panel these checks opened closes, and stops nothing
      expect(hub.count("chat_stop")).toBe(when === "after not_sent" ? 1 : 0);
      expect(pane()!.innerHTML.replace(' data-ring="on"', "")).toBe(before); // focus came back to the Chats button
      expect(boxOf().value).toBe(when === "after not_sent" ? "first question" : "");
    });
  }

  test("one new chat at a time (S9): ⌘N or ✎ while the new chat waits for Codex goes back to it, no other chat_new; once saved, ⌘N makes a new one", async () => {
    const { hub, host, rowOf, boxOf, pane, newRow } = await shell([row("b")]);
    await send(boxOf(), "waiting question");
    await click(rowOf("b"));
    await hub.resolve("chat_open", "b");
    expect(newRow()!.querySelector(".end")!.textContent).toBe(T.list.working); // its first turn runs, hidden
    await key(window, { key: "n", metaKey: true });
    expect(hub.count("chat_new")).toBe(1);
    expect(pane()!.getAttribute("data-chat")).toBe("made-1");
    expect(newRow()!.getAttribute("aria-current")).toBe("true");
    await click(rowOf("b"));
    await click(newRow());
    expect(hub.count("chat_new")).toBe(1);
    expect(pane()!.getAttribute("data-chat")).toBe("made-1");
    expect(hub.calls.filter(([c, x]) => c === "chat_open" && x?.chat === "made-1")).toEqual([]);
    await click(newRow()); // the open one: nothing changes
    expect(hub.count("chat_new")).toBe(1);
    await hub.resolve("chat_send", "made-1", "answer");
    expect(rowOf("waiting question")).not.toBeNull(); // saved: its own row now
    await key(window, { key: "n", metaKey: true });
    expect(hub.count("chat_new")).toBe(2);
    void host;
  });

  test("one new chat at a time: after not_sent, ⌘N from another chat goes back to it with its message and draft", async () => {
    const { hub, rowOf, boxOf } = await shell([row("b")]);
    await send(boxOf(), "first question");
    await key(window, { key: "Escape" });
    await hub.reject("chat_send", "made-1", "not_sent");
    await type(boxOf(), `${boxOf().value}\n\nand a draft`);
    await click(rowOf("b"));
    await hub.resolve("chat_open", "b");
    await key(window, { key: "n", metaKey: true });
    expect(hub.count("chat_new")).toBe(1);
    expect(boxOf().value).toBe("first question\n\nand a draft");
  });

  test("the row is named by the message Codex took, not by one stopped before it took it", async () => {
    const { hub, boxOf, rowsShown } = await shell([row("b")]);
    await send(boxOf(), "question A");
    await key(window, { key: "Escape" });
    await hub.reject("chat_send", "made-1", "not_sent");
    await send(boxOf(), "question B"); // written over the message that came back
    await hub.resolve("chat_send", "made-1", "answer B");
    expect(rowsShown().map((b) => b.querySelector(".title")!.textContent)).toEqual(["question B", "b"]);
  });

  test("seeded: a new chat ends not_sent, stopped or done, then 0–7 other chats open under caps of 1–5; nothing it had is lost", async () => {
    for (let run = 0; run < 60; run++) {
      const r = random(9000 + run);
      const cap = 1 + Math.floor(r() * 5);
      const end = (["not_sent", "not_sent", "stopped", "done"] as const)[Math.floor(r() * 4)];
      const visits = Math.floor(r() * 8);
      const why = `run ${run}: cap ${cap}, ${end}, ${visits} other chats`;
      const hub = fakeHub();
      const host = await mountShell(hub, cap);
      await hub.resolve("chat_list", undefined, { chats: others.map((c) => row(c)), next: null });
      await hub.resolve("chat_new");
      const d = dom(host);
      await send(d.boxOf(), "first question");
      if (end !== "not_sent") await hub.piece({ chat: "made-1", turn: 1, item: "m1", text: "partial" });
      if (end === "done") await hub.resolve("chat_send", "made-1", "partial answer");
      else {
        await key(window, { key: "Escape" });
        await hub.reject("chat_send", "made-1", end);
      }
      await type(d.boxOf(), d.boxOf().value === "" ? "a draft" : `${d.boxOf().value}\n\na draft`);
      const box = d.boxOf().value;
      for (let i = 0; i < visits; i++) {
        const c = others[Math.floor(r() * others.length)];
        if (d.pane(c)?.hidden === false) continue;
        await click(d.rowOf(c));
        if (hub.has("chat_open", c)) await hub.resolve("chat_open", c);
      }
      const saved = end !== "not_sent";
      if (!saved) {
        expect(d.pane("made-1"), why).not.toBeNull(); // the cap never dropped it
        if (visits > 0 && tempRow(host) && d.pane("made-1")!.hidden) await click(tempRow(host));
      } else {
        expect(d.rowOf("first question"), why).not.toBeNull(); // saved: it has its row
        if (d.pane("made-1")?.hidden !== false) await click(d.rowOf("first question"));
        if (hub.has("chat_open", "made-1")) await hub.resolve("chat_open", "made-1");
      }
      expect(d.boxOf("made-1").value, why).toBe(box);
      if (!saved) expect(hub.calls.filter(([c, x]) => c === "chat_open" && x?.chat === "made-1"), why).toEqual([]);
      await act(async () => roots.pop()!.root.unmount());
    }
    // 60 rounds that each mount the whole screen: ~1 s on an idle laptop, 2.6–4.8 s on the CI runner (it shares 2 CPUs with the other heavy files).
    // The 5 s default is for one scenario, so it sat on the edge (#124). Like the other seeded loops, this one names its own budget (12× the slowest CI run).
  }, 60_000);
});

describe("S8 seeded orders on the screen", () => {
  test(`${RUNS} rounds with a cap of 1 chat (property 4): only quiet chats go, the cap holds once one is quiet, a dropped chat keeps its box`, async () => {
    let dropped = 0;
    let reopened = 0;
    let unloaded = 0;
    for (let run = 0; run < RUNS; run++) {
      const { seed, chats, order: mixed } = round(20261203 + run);
      const order = withOpens(mixed, chats);
      const why = (n: number, extra = "") => `seed ${seed}, step ${n} ${JSON.stringify(order[n] ?? null)} ${extra}`;
      const all = await envFor(chats, null, 1, ([false, "after", "batch", "batch-first"] as const)[run % 4]);
      const solos = new Map<string, Env>();
      for (const c of chats) solos.set(c, await envFor(chats, c));
      const gone = new Set<string>(); // dropped at least once
      // reopened once: the fake Codex gives no saved turns back, so from here on it may differ from the chat alone
      const diverged = new Set<string>();
      let releases = 0;
      for (const [n, step] of order.entries()) {
        const wasThere = step.kind === "switch" && dom(all.host).pane(step.to) !== null;
        const kept = chats.filter((c) => dom(all.host).pane(c) !== null);
        await apply(all, step, chats);
        if (step.kind === "switch" && !wasThere && gone.has(step.to) && all.hub.has("chat_open", step.to)) {
          // reopened after the cap dropped it: Codex gives it back; the box has what it had
          await all.hub.resolve("chat_open", step.to, { chat: step.to, loaded: false, turns: [], lastTurn: all.hub.turnsOf(step.to) });
          if (!diverged.has(step.to)) {
            expect(dom(all.host).boxOf(step.to).value, why(n, `the box of ${step.to} after it came back`)).toBe(dom(solos.get(step.to)!.host).boxOf(step.to).value);
            reopened++;
          }
          diverged.add(step.to);
        }
        const touched = step.kind === "crash" ? chats : step.kind === "switch" ? [step.to] : [step.chat];
        for (const c of touched) await apply(solos.get(c)!, step, chats);
        // every chat the window let go of was quiet then (the same chat alone shows it)
        for (const c of kept) {
          if (dom(all.host).pane(c) !== null) continue;
          const p = dom(solos.get(c)!.host).pane(c);
          if (!diverged.has(c) && p) expect(quietOnScreen(p), why(n, `${c} dropped while not quiet: ${view(solos.get(c)!, c)}`)).toBe(true);
          gone.add(c);
          dropped++;
        }
        // unloading: Codex is told to let go only of a chat that is gone from the screen, or hidden and idle
        const calls = all.hub.calls.filter(([cmd]) => cmd === "chat_release");
        for (const [, args] of calls.slice(releases)) {
          const c = String(args?.chat);
          if (!chats.includes(c)) continue; // the unsent new chat of the start
          const p = dom(all.host).pane(c);
          if (p) expect(p.hasAttribute("hidden") && idleOnScreen(p), why(n, `${c} released while open or busy`)).toBe(true);
          unloaded++;
        }
        releases = calls.length;
        // the cap holds as soon as a chat other than the open one is quiet
        const panes = [...all.host.querySelectorAll("section.pane")];
        // (a steer in flight is not on screen when its turn went with not_sent: its text comes back to the box later)
        const steering = (p: Element) => all.hub.has("chat_steer", p.getAttribute("data-chat") ?? "");
        if (panes.length > 1) for (const p of panes.filter((x) => x.hasAttribute("hidden"))) expect(quietOnScreen(p) && !steering(p), why(n, "over the cap with a quiet chat")).toBe(false);
        // chats never dropped still equal themselves alone
        for (const c of touched) if (step.kind !== "switch" && !gone.has(c)) expect(view(all, c), why(n, `chat ${c}`)).toBe(view(solos.get(c)!, c));
      }
      for (const { root, host } of roots.splice(0)) {
        await act(async () => root.unmount());
        host.remove();
      }
    }
    if (RUNS >= 250) {
      expect(dropped).toBeGreaterThan(RUNS / 2);
      expect(unloaded).toBeGreaterThan(dropped);
      expect(reopened).toBeGreaterThan(RUNS / 10);
    }
  }, 600_000);

  test(`${RUNS} rounds of 2–3 chats: each chat as if alone (1, 3), nothing lost (2), marks (5)`, async () => {
    let compared = 0;
    let marked = 0;
    for (let run = 0; run < RUNS; run++) {
      const { seed, chats, order: mixed } = round(20261203 + run);
      const order = withOpens(mixed, chats);
      const r = random(seed ^ 0x5eed);
      const why = (n: number, extra = "") => `seed ${seed}, step ${n} ${JSON.stringify(order[n] ?? null)} ${extra}`;
      const all = await envFor(chats, null, MAX_PANES, ([false, "after", "batch", "batch-first"] as const)[run % 4]);
      const solos = new Map<string, Env>();
      for (const c of chats) solos.set(c, await envFor(chats, c));
      for (const [n, step] of order.entries()) {
        await apply(all, step, chats);
        // property 3: payloads for no chat or an unknown chat (only the window gets them; the solos must still match)
        if (r() < 0.15) await all.hub.piece({ chat: r() < 0.5 ? "ghost" : undefined, turn: 1, item: "m1", text: "GHOST" });
        const touched = step.kind === "crash" ? chats : step.kind === "switch" ? [step.to] : [step.chat];
        for (const c of touched) {
          const solo = solos.get(c)!;
          await apply(solo, step, chats);
          if (step.kind === "switch") continue; // a switch changes nothing in the chat (it only opens it the first time)
          // property 1: the chat equals the same chat replayed alone, open all the time
          expect(view(all, c), why(n, `chat ${c}`)).toBe(view(solo, c));
          compared++;
        }
      }
      // Rust answers every steer in the end (S7 waits for them before it gives text back): the rest are not_running
      for (const env of [all, ...solos.values()]) {
        for (const c of chats) while ((env.solo ?? c) === c && env.hub.has("chat_steer", c)) await env.hub.reject("chat_steer", c, "not_running");
      }
      for (const c of chats) {
        const solo = solos.get(c)!;
        expect(project(order, c).length, why(order.length)).toBeGreaterThan(0);
        expect(view(all, c), why(order.length, `end, chat ${c}`)).toBe(view(solo, c));
        // property 2: every text typed in this chat is still shown in it, and in no other chat
        const shown = (env: Env, x: string) => {
          const p = dom(env.host).pane(x);
          return p ? `${p.querySelector("main")!.textContent}\n${p.querySelector("textarea")!.value}\n${p.querySelector(".queued")?.textContent ?? ""}` : "";
        };
        for (const t of all.typed.get(c) ?? []) {
          expect(shown(all, c), why(order.length, `typed ${t}`)).toContain(t);
          for (const o of chats) if (o !== c) expect(shown(all, o), why(order.length, `typed ${t} in ${o}`)).not.toContain(t);
        }
        expect(shown(all, c)).not.toContain("GHOST");
        expect(shown(all, c), why(order.length, "an event of a stopped turn came late")).not.toContain("LATE");
      }
      // property 5: marks exactly as the rule says, on the order that really happened
      // a chat answering again (its queue sent in the background) shows ■ Working instead (answers.md 1)
      const want = [...marksAtEnd(all.log, chats)].filter((c) => !all.hub.has("chat_send", c)).sort();
      for (const c of chats) {
        const meta = dom(all.host).rowOf(c)?.querySelector(".end")?.textContent ?? "";
        expect(meta.includes(T.status.working), why(order.length, `working ${c}`)).toBe(all.hub.has("chat_send", c) && dom(all.host).rowOf(c) !== null);
      }
      const got = dom(all.host).marks().map((m) => m.split(":")[0]).sort();
      expect(got, why(order.length, `marks; log ${JSON.stringify(all.log)}`)).toEqual(want);
      marked += want.length;
      for (const { root, host } of roots.splice(0)) {
        await act(async () => root.unmount());
        host.remove();
      }
    }
    expect(compared).toBeGreaterThan(RUNS * 5);
    if (RUNS >= 250) expect(marked).toBeGreaterThan(RUNS / 10);
  }, 600_000);
});
