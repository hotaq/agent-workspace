// Checks the S8 seeded-test helpers themselves, before the screen they will drive exists.
import { describe, expect, test } from "vitest";
import { chatScript, marksAtEnd, mix, openAtEnd, project, random, round, type Step } from "./chat-schedule";

const RUNS = Number(process.env.S8_RUNS ?? 250);
const chatOf = (s: Step) => (s.kind === "owner" || s.kind === "rust" ? s.chat : null);

describe("S8 seeded orders", () => {
  test("the same seed gives the same round; another seed another one", () => {
    expect(round(20261203)).toEqual(round(20261203));
    expect(JSON.stringify(round(20261203).order)).not.toEqual(JSON.stringify(round(20261204).order));
  });

  test(`every round (${RUNS} seeds): each chat's own order is kept, nothing lost or added, owner steps only in the open chat`, () => {
    let crashes = 0;
    let marked = 0;
    for (let run = 0; run < RUNS; run++) {
      const { seed, chats, scripts, order } = round(20261203 + run);
      const why = `seed ${seed}`;
      expect(chats.length, why).toBeGreaterThanOrEqual(2);
      // projection = the chat's own script (+ crashes): the input of the isolation property
      for (const [i, c] of chats.entries()) {
        expect(project(order, c).filter((s) => s.kind !== "crash"), why).toEqual(scripts[i]);
      }
      expect(order.filter((s) => chatOf(s) !== null).length, why).toBe(scripts.flat().length);
      expect(order.filter((s) => s.kind === "crash").length, why).toBeLessThanOrEqual(1);
      crashes += order.some((s) => s.kind === "crash") ? 1 : 0;
      let open = chats[0];
      for (const s of order) {
        if (s.kind === "switch") {
          expect(s.to, why).not.toBe(open);
          open = s.to;
        }
        if (s.kind === "owner") expect(s.chat, why).toBe(open);
      }
      expect(openAtEnd(order, chats[0]), why).toBe(open);
      const marks = marksAtEnd(order, chats);
      expect(marks.has(open), why).toBe(false);
      marked += marks.size;
    }
    // the rounds really cover crashes and background endings
    if (RUNS >= 250) {
      expect(crashes).toBeGreaterThan(RUNS / 10);
      expect(marked).toBeGreaterThan(RUNS / 5);
    }
  });

  test("a script: open first; each turn sends before its pieces and ends once; a failed open has no turns", () => {
    for (let s = 0; s < 200; s++) {
      const steps = chatScript(random(s), "x");
      expect(steps[0].kind).toBe("rust");
      if ((steps[0] as { what: string }).what !== "open_ok") expect(steps).toHaveLength(1);
      const turns = new Set(steps.flatMap((x) => (x.kind === "owner" && x.what === "send" ? [x.turn] : [])));
      for (const t of turns) {
        const mine = steps.filter((x) => "turn" in x && x.turn === t);
        expect((mine[0] as { what: string }).what).toBe("send");
        expect(mine.filter((x) => x.kind === "rust" && ["done", "error", "stopped", "not_sent", "stop_late", "stop_slow"].includes(x.what))).toHaveLength(1);
      }
    }
  });

  test("marks: an ending while another chat is open marks it; opening it or being open when it comes does not", () => {
    const a = (what: "done" | "error", chat: string): Step => ({ kind: "rust", chat, what, turn: 1 });
    const send = (chat: string): Step => ({ kind: "owner", chat, what: "send", turn: 1 });
    const to = (c: string): Step => ({ kind: "switch", to: c });
    expect([...marksAtEnd([send("A"), to("B"), a("done", "A")], ["A", "B"])]).toEqual(["A"]);
    expect([...marksAtEnd([send("A"), a("done", "A"), to("B")], ["A", "B"])]).toEqual([]); // drawn while open
    expect([...marksAtEnd([send("A"), to("B"), a("error", "A"), to("A"), to("B")], ["A", "B"])]).toEqual([]); // opened since
    expect([...marksAtEnd([send("A"), to("B"), { kind: "crash" }], ["A", "B"])]).toEqual(["A"]); // crash while running
    expect([...marksAtEnd([send("A"), { kind: "crash" }, to("B")], ["A", "B"])]).toEqual([]); // crash drawn while open
    const stop: Step[] = [send("A"), { kind: "owner", chat: "A", what: "stop", turn: 1 }, to("B"), { kind: "rust", chat: "A", what: "stopped", turn: 1 }];
    expect([...marksAtEnd(stop, ["A", "B"])]).toEqual([]); // a stop is the owner's own act
  });

  test("the 250 seeded rounds of the screen test include Stops before Codex took the turn (not_sent)", () => {
    let n = 0;
    for (let run = 0; run < 250; run++) n += round(20261203 + run).order.filter((x) => x.kind === "rust" && x.what === "not_sent").length;
    expect(n).toBeGreaterThan(10);
  });

  test("mix keeps one chat's order even with no switches needed", () => {
    const r = random(7);
    const one = chatScript(r, "only");
    expect(project(mix(r, [one], false), "only")).toEqual(one);
  });
});
