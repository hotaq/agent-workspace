// S29 (A2): the one quiet line under a reply that folds its steps and its interim texts (native <details>, closed; no frame).
// What is inside is drawn only once it is open, so a long turn costs nothing while it is closed.
import { type ReactNode, useState } from "react";
import { Chevron } from "../../ui/icons.tsx";

export function Fold({ label, busy, children }: { label: string; busy: boolean; children: () => ReactNode }) {
  const [open, setOpen] = useState(false);
  return (
    <details className="fold" open={open} data-testid="fold">
      <summary
        aria-expanded={open}
        onClick={(e) => {
          e.preventDefault(); // we hold "open" ourselves, so the body is drawn only while it is open
          setOpen(!open);
        }}
      >
        {busy && <span className="spin-s" aria-hidden="true" />}
        <span className="fold-label">{label}</span>
        <Chevron to="down" />
      </summary>
      {open && <div className="fold-body">{children()}</div>}
    </details>
  );
}
