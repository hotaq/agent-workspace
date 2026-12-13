// S19: the popup above the box while it holds "/" and letters (design direction A, S19-slash-menu). Focus never leaves the box:
// the rows are options of a listbox the textarea points at with aria-activedescendant, and a mouse press on a row does not move focus.
import { T } from "../../copy/strings.ts";
import { type CommandName, type Row } from "./slash.ts";

const DESC: Record<CommandName, string> = { compact: T.slash.compact };

/** The id of a row, for the box's aria-activedescendant */
export const slashId = (uid: string, name: CommandName) => `slash${uid}-${name}`;
export const slashListId = (uid: string) => `slashlist${uid}`;

/** `typed` letters after the "/" are underlined in the name */
const named = (name: string, typed: string) => (
  <>/<mark>{name.slice(0, typed.length)}</mark>{name.slice(typed.length)}</>
);

export const SlashMenu = ({ uid, typed, matches, active, row, onPick }: {
  uid: string; typed: string; matches: CommandName[]; active: number; row: Row; onPick: (name: CommandName) => void;
}) => {
  const off = row !== "ok";
  const reason = row === "claude" ? T.slash.claude : row === "starting" ? T.slash.starting : T.slash.busy;
  return (
    <div className="menu up wide slash-pick" id={slashListId(uid)} role="listbox" aria-label={T.slash.label}>
      <div className="menu-label" aria-hidden="true">{T.slash.label}</div>
      {matches.map((name, i) => (
        <button key={name} id={slashId(uid, name)} type="button" className="mi two" role="option" tabIndex={-1}
          aria-selected={!off && i === active} aria-disabled={off || undefined}
          onMouseDown={(e) => e.preventDefault()} onClick={() => onPick(name)}>
          <span className="txt"><span className="t">{named(name, typed)}</span><small>{off ? reason : DESC[name]}</small></span>
        </button>
      ))}
      <p className="pick-keys">{off ? T.slash.keysOff : T.slash.keys}</p>
    </div>
  );
};
