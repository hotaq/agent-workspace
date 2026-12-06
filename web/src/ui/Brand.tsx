// The Thoth mark (brand "Pylon", owner 2026-12-05; design/brand/thoth-pylon/): a temple gate with the ibis in its door,
// drawn at 16 px before the app's name in the header. Decorative: the name next to it is the text.
const HEAD = "M24 15.5a12.5 12.5 0 0 1 11.6 7.8C47.5 26.5 55.5 38.5 58.5 55.5a1.6 1.6 0 0 1-3 .9C50.5 43 44.5 36.5 35.4 34.6A12.5 12.5 0 1 1 24 15.5Z";

/** `size`: 16 px in the header; 22 px as the Thinking slider's thumb (S14) */
export function Mark({ size = 16 }: { size?: number }) {
  return (
    <svg className="mark-brand" viewBox="0 0 64 64" width={size} height={size} aria-hidden="true" focusable="false">
      <path className="stone" d="M5 61 12 10h40l7 51Z" />
      <rect className="stone" x="9" y="6" width="46" height="4" rx="1" />
      <path className="door" d="M25 61V36a7 7 0 0 1 14 0v25Z" />
      <g transform="translate(25.5 31) scale(.3)">
        <path className="ibis" d={HEAD} />
        <circle className="door" cx="26.5" cy="26" r="2.8" />
      </g>
    </svg>
  );
}
