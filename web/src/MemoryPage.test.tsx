import { act } from "react";
import { createRoot } from "react-dom/client";
import { expect, test, vi } from "vitest";
import type { Api } from "./chat.ts";
import { click, useHarness } from "./chats.test.kit.tsx";
import { MemoryPage } from "./MemoryPage.tsx";

useHarness();

test("a folder list that arrives after switching to All chats never populates the other scope", async () => {
  const folder = "/sample/demo-app";
  const waits = Promise.withResolvers<unknown>();
  const list = (text: string) => ({ notes: [{ id: "same", text, updatedAt: 0 }], bytes: text.length, limit: 8192 });
  const invoke = vi.fn().mockReturnValueOnce(waits.promise).mockResolvedValueOnce(list("All chat note"));
  const api: Api = { invoke, listen: async () => () => {} };
  const host = document.createElement("div");
  document.body.appendChild(host);
  const root = createRoot(host);
  try {
    await act(async () => root.render(<MemoryPage api={api} folder={folder} behind={false} onClose={() => {}} />));
    await click(host.querySelector('[role="tab"]'));
    await act(async () => waits.resolve(list("Former folder note")));
    expect(invoke.mock.calls).toEqual([["memory_list", { folder }], ["memory_list", { folder: null }]]);
    expect(host.querySelector('[role="tabpanel"]')?.textContent).toContain("All chat note");
    expect(host.querySelector('[role="tabpanel"]')?.textContent).not.toContain("Former folder note");
  } finally {
    await act(async () => root.unmount());
    host.remove();
  }
});
