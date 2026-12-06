// Dev-only page: every S15 display state on the real tokens.css + app.css (docs/design/S15-claude-ui/spec.md).
// Sample data only. Open with `npx vite` → /gallery.html; the build only has index.html, so this never ships.
import { createRoot } from "react-dom/client";
import "../styles/tokens.css";
import "../styles/app.css";
import "./gallery.css";
import { T } from "../copy/strings.ts";
import { type Engine, EngineIcon, Glyph } from "../ui/icons.tsx";
import { ClaudeStateRow, type ClaudeRowState, ClosedCard, GroupLabel, ReplyBy, RestartLine, SignInCard, type SignInPhase, SwitchLine, UsageNote } from "../features/claude/ClaudeLook.tsx";

const no = () => {};
const ROWS: [string, Engine, string?][] = [["Plan a reading list", "claude"], ["Seed the demo table", "codex"], ["Fix the week number", "codex", "Working"], ["Draft a short bio", "claude", "Done"]];
const Row = ({ m, on }: { m: string; on?: boolean }) => (
  <button className="mi two" type="button" role="menuitemradio" aria-checked={!!on} tabIndex={-1}>
    <span className="txt">{m}<small>Sample description</small></span>
    {on && <span className="ck"><Glyph name="ok" /></span>}
  </button>
);
const Menu = ({ claude }: { claude: ClaudeRowState | "in" }) => (
  <div className="menu wide pick-menu" role="menu" aria-label={`Claude: ${claude}`}>
    <div className="menu-label" aria-hidden="true">{T.model.label}</div>
    <GroupLabel engine="codex" />
    <Row m="sample-codex" on={claude !== "in"} />
    <GroupLabel engine="claude" />
    {claude === "in" ? <><Row m="sample-claude-large" on /><Row m="sample-claude-small" /></> : <ClaudeStateRow state={claude} onAct={no} />}
  </div>
);
const Section = ({ title, children }: { title: string; children: React.ReactNode }) => (
  <section className="g-sec"><h3 className="group label">{title}</h3>{children}</section>
);

function Gallery() {
  return (
    <main className="g">
      <div className="col">
        <Section title="Chat list: engine icon on every row">
          <nav className="chats g-list"><ul>
            {ROWS.map(([t, e, end], i) => (
              <li key={t}><button className="row" type="button" aria-current={i === 0 || undefined}>
                <EngineIcon engine={e} name={T.engine[e]} />
                <span className="title">{t}</span>
                {end && <span className="end"><span className={`row-mark ${end === "Done" ? "done" : "working"}`} aria-hidden="true" />{end}</span>}
              </button></li>
            ))}
          </ul></nav>
        </Section>
        <Section title="Switching engine in a chat">
          <div className="you">Suggest five books to start learning about UX</div>
          <div className="codex"><ReplyBy engine="codex" model="sample-codex" /><p>Here are five good places to start. (sample reply)</p></div>
          <SwitchLine engine="claude" model="sample-claude-large" />
          <div className="you">Which one should I read first?</div>
          <div className="codex"><ReplyBy engine="claude" model="sample-claude-large" /><p>Start with the one on everyday design. (sample reply)</p></div>
          <RestartLine />
          <div className="you">And after that?</div>
        </Section>
        <Section title="Usage note under the box (first time only)">
          <UsageNote engine="claude" />
        </Section>
        <Section title="Sign in">
          {(["ready", "waiting", "failed"] as SignInPhase[]).map((p) => <SignInCard key={p} phase={p} inChat={false} onSignIn={no} onCancel={no} onNotNow={no} />)}
          <SignInCard phase="ready" inChat onSignIn={no} onCancel={no} onNotNow={no} />
        </Section>
        <Section title="When Claude closes">
          {(["lost", "stopfail", "idle", "full"] as const).map((w) => <ClosedCard key={w} why={w} />)}
        </Section>
        <Section title="Model picker: the Claude group">
          <div className="g-menus">
            {(["in", "out", "downloading", "failed", "folder"] as const).map((c) => <Menu key={c} claude={c} />)}
          </div>
        </Section>
      </div>
    </main>
  );
}

createRoot(document.getElementById("root")!).render(<Gallery />);
