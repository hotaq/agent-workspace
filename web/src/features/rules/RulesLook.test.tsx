import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, test } from "vitest";
import { R } from "../../copy/rules.ts";
import { type RuleAct, RuleLine, type RuleLineView, type RulePanel, type RuleRow, RulesSection } from "./RulesLook.tsx";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let root: Root, host: HTMLElement;
const acts: RuleAct[] = [];
beforeEach(() => { host = document.body.appendChild(document.createElement("div")); root = createRoot(host); acts.length = 0; });
afterEach(() => { act(() => root.unmount()); host.remove(); });
const line = (l: RuleLineView) => act(() => root.render(<RuleLine line={l} bot="Coder" onAct={(a) => acts.push(a)} onText={() => {}} />));
const no = () => {};
const section = (rows: RuleRow[] | null, panel?: RulePanel) => act(() => root.render(<RulesSection bot="Coder" rows={rows} panel={panel} onAdd={no} onEdit={no} onUndo={no} onText={no} onDelete={no} onCancel={no} onSave={no} onRetry={no} />));
const buttons = () => [...host.querySelectorAll("button")].map((b) => b.textContent + (b.disabled || b.getAttribute("aria-disabled") === "true" ? " (off)" : ""));
const many = (n: number): RuleRow[] => Array.from({ length: n }, (_, i) => ({ id: `r${i}`, text: `rule ${i}` }));

test("a card names the bot, shows the whole rule and answers Esc; a rule is text, never HTML", () => {
  const text = `<b>${"ก".repeat(190)}</b>`;
  line({ kind: "ask", text });
  expect(host.querySelector(".tgt")!.textContent).toBe(`“${text}”`);
  expect(host.textContent).toContain("Coder will follow it in every new chat.");
  expect(buttons()).toEqual(["Don’t addEsc", "Edit", "Add rule"]);
  act(() => { host.querySelector("button")!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })); });
  expect(acts).toEqual(["no"]);
  line({ kind: "swap", old: "a", text: "b" });
  expect(host.querySelector(".two")!.textContent).toBe("Old “a” New “b”");
  expect(buttons()).toEqual(["Keep oldEsc", "Keep both", "Replace"]);
});

test("200 characters pass, 201 turn Add rule and Save off and say how many", () => {
  line({ kind: "edit", text: "😀".repeat(200) });
  expect(buttons()).toEqual(["CancelEsc", "Add rule"]);
  line({ kind: "edit", text: "ก".repeat(201) });
  expect(buttons()).toEqual(["CancelEsc", "Add rule (off)"]);
  expect(host.querySelector(".bad")!.textContent).toBe("1 character too long. Make it shorter to add it.");
  section(many(2), { id: "r1", text: "ก".repeat(236) });
  expect(host.querySelector(".rule-err")!.textContent).toBe("36 characters too long. Make it shorter to save it.");
  expect(buttons()).toContain("Save (off)");
});

test("the lines the owner has not seen yet, word for word; each opens the rules", () => {
  const said = (["unreadable", "secret", "hidden", "notUndone"] as const).map((why) => {
    line({ kind: "problem", why });
    expect(buttons()).toEqual(["Open rules"]);
    return host.querySelector(".verb")!.textContent;
  });
  expect(said).toEqual(["Rule not added. Thoth can’t read Coder’s rules.", "Rule not added. It looks like a password or key.", "Rule not added. It has hidden characters.", "Not undone. This rule was changed or deleted."]);
});

test("a refused text stays in the field with the reason, and Save is back after a change", () => {
  for (const [error, said] of [[R.settings.refused.secret, "Rule not saved. It looks like a password or key."], [R.settings.refused.hidden, "Rule not saved. It has hidden characters."]] as const) {
    section(many(2), { id: "r1", text: "typed", error });
    const field = host.querySelector("textarea")!;
    expect([field.value, field.getAttribute("aria-invalid")]).toEqual(["typed", "true"]);
    expect(document.getElementById(field.getAttribute("aria-describedby")!)!.textContent).toBe(said);
    expect(buttons()).toContain("Save (off)");
    section(many(2), { id: "r1", text: "typed again" });
    expect(host.querySelector(".rule-err")).toBeNull();
    expect(buttons()).toContain("Save");
  }
});

test("the section: 20 rules turn Add rule off, a deleted one gives the place back, unreadable rules can only be tried again", () => {
  section(many(20));
  expect(buttons().at(-1)).toBe("Add rule (off)");
  section(many(20).map((r, i) => (i ? r : { ...r, gone: true })));
  expect([buttons()[0], buttons().at(-1)]).toEqual(["Undo", "Add rule"]);
  section([]);
  expect(host.textContent).toContain("No rules yet.");
  section([], { id: null, text: "" });
  expect(buttons()).toEqual(["Cancel", "Save (off)"]);
  section(null);
  expect(buttons()).toEqual(["Try again"]);
});
