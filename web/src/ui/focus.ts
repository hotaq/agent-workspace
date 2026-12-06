/** Show a programmatically focused element's ring after its first key press. */
export function focusWithDeferredRing(
  element: HTMLElement, { preventScroll = true, showRing = false } = {},
): () => void {
  element.dataset.ring = showRing ? "on" : "off";
  element.focus({ preventScroll });
  const reveal = () => { element.dataset.ring = "on"; };
  const clear = () => {
    delete element.dataset.ring;
    element.removeEventListener("keydown", reveal, true);
    element.removeEventListener("blur", clear);
  };
  if (!showRing) element.addEventListener("keydown", reveal, { capture: true, once: true });
  element.addEventListener("blur", clear, { once: true });
  return clear;
}
