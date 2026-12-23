// S33 avatars, direction C (docs/design/S33-bots/avatars.md): the Thoth ibis in its door, in the bot's colour. The role
// picks the frame's outline and the badge; a typed role shows its first letter. All motion is CSS (bots.css).
// Decorative (aria-hidden): the bot's name and role are always written beside it.
import "./bots.css";
import type { ReactNode } from "react";

/** 1 to 8 (avatars.md); 8 is the brand sand, Default's */
export type BotColour = 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8;

const BADGES: Record<string, ReactNode> = {
  code: <path d="M5.5 4L2 8l3.5 4M10.5 4L14 8l-3.5 4" />,
  research: <><circle cx="7" cy="7" r="4" /><path d="M10 10l3.5 3.5" /></>,
  writing: <path d="M3 13l.8-3.2L10.5 3l2.5 2.5-6.7 6.7z" />,
  planning: <><rect x="2.5" y="3.5" width="11" height="10" rx="1.5" /><path d="M2.5 7h11M5.5 2v3M10.5 2v3" /></>,
  data: <path d="M3.5 13V9M8 13V3.5M12.5 13V7" />,
  study: <path d="M8 4.5C6.5 3.3 4.5 3 2.5 3.3v9c2-.3 4 0 5.5 1.2 1.5-1.2 3.5-1.5 5.5-1.2v-9C11.5 3 9.5 3.3 8 4.5zM8 4.5v9" />,
};

export const shownCount = (n: number) => (n > 99 ? "99+" : n);

/** What a role draws: a preset's key, or the letter of a typed one. An empty role draws as General. */
export function roleMark(role: string): { shape: string; letter: string | null } {
  const text = role.trim();
  const key = text.toLowerCase();
  if (key === "" || key === "general") return { shape: "general", letter: null };
  if (Object.hasOwn(BADGES, key)) return { shape: key, letter: null };
  const [first] = new Intl.Segmenter(undefined, { granularity: "grapheme" }).segment(text);
  return { shape: "general", letter: first.segment.toUpperCase() };
}

/** `size` in px: 28 rows and role options, 48 pins, 24 chat header, 56 the New bot preview */
export function BotAvatar({ role, colour, size = 28, unread = 0, needs = false, working = false }: {
  role: string; colour: BotColour; size?: number; unread?: number; needs?: boolean; working?: boolean;
}) {
  const { shape, letter } = roleMark(role);
  return (
    <span className="bot-av" data-shape={shape} data-colour={colour} data-working={working || undefined} aria-hidden="true" style={{ width: size, height: size, fontSize: size }}>
      <svg viewBox="0 0 96 96" focusable="false">
        <rect className="tile" width="96" height="96" />
        <path className="door" d="M10 96V42a32 32 0 0 1 64 0V96Z" />
        {needs && <path className="needs" d="M10 96V42a32 32 0 0 1 64 0V96" />}
        <path className="ibis" d="M26 96C20 76 27 59 38 51L48 51C61 59 68 74 64 96Z" />
        <path className="neck" d="M42 67C50 71 56 79 58 90" />
        {/* two groups: the hop and the nod can run at once */}
        <g className="av-hop"><g className="av-head">
          <circle className="ibis" cx="42" cy="36" r="13.5" />
          <path className="ibis" d="M52 29C68 32 78 46 80 68a1.8 1.8 0 0 1-3.4.8C71 50 62 42 52 42Z" />
          <g className="av-eye">
            <circle className="tile" cx="45.5" cy="34" r="5" />
            <circle className="door" cx="46.5" cy="34" r="2.6" />
          </g>
        </g></g>
      </svg>
      {(letter || shape !== "general") && (
        <span className="badge">{letter ? <i>{letter}</i> : <svg viewBox="0 0 16 16" focusable="false">{BADGES[shape]}</svg>}</span>
      )}
      {unread > 0 && <span className="bot-count">{shownCount(unread)}</span>}
    </span>
  );
}
