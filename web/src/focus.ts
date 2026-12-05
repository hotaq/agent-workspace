/** Focus the safe default immediately. Show its ring at the first key press. */
export function focusWithDeferredRing(button: HTMLButtonElement): () => void {
  button.dataset.ring = "off";
  button.focus({ preventScroll: true });
  const reveal = () => { button.dataset.ring = "on"; };
  const clear = () => {
    delete button.dataset.ring;
    document.removeEventListener("keydown", reveal, true);
    button.removeEventListener("blur", clear);
  };
  document.addEventListener("keydown", reveal, { capture: true, once: true });
  button.addEventListener("blur", clear, { once: true });
  return clear;
}
