// Dev-only page: every S18 L3 Notes state on the real tokens.css + app.css. Sample data only. `npx vite` →
// /notes.html#view (states below); the build only has index.html, so this never ships. A narrow window shows one
// side: #list shows the list, every other state the note.
import { createRoot } from "react-dom/client";
import "../styles/tokens.css";
import "../styles/app.css";
import { T } from "../copy/strings.ts";
import { N } from "../copy/notes.ts";
import { Mark } from "../ui/Brand.tsx";
import {
  AccessView, Backlinks, BlockedImage, type Bot, LinkPicker, NoteBody, NoteCrumb, NoteDeleted, NoteEditor, NoteHead, NoteList, NoteMenu,
  NotesEmpty, NotesLoadError, NotesSplit, NoteSuggestCard, SeenBy, type Summary, UnsafeLink, UnsharedBanner, WikiLink,
} from "../features/notes/NotesLook.tsx";

const no = () => {};
const s = (id: string, folder: string, title: string, size: number): Summary => ({ id, folder, title, tags: [], size, rev: "1" });
const NOTES = [
  s("a", "Team rules", "Reply style", 410), s("b", "Team rules", "Review rules", 620),
  s("c", "demo-app", "demo-app overview", 930), s("d", "demo-app", "Test commands", 820), s("e", "demo-app", "Data model", 1230),
  s("f", "demo-app", "Release checklist", 240), s("g", "Writing", "Blog voice", 510), s("h", "Personal", "Groceries", 120),
];
const FOLDERS = [...new Set(NOTES.map((n) => n.folder))].map((f) => [f, NOTES.filter((n) => n.folder === f)] as [string, Summary[]]);
const BOTS: Bot[] = [{ agent: "default", label: "Default" }];
const by = (id: string) => NOTES.find((n) => n.id === id)!;
const DRAFT = "A small notes app for iPad (Tauri 2 + React). It runs in portrait\nand landscape and saves on the device.\n\n- Run the tests with the steps in [[Test commands]].\n- Tables and fields are in [[Data model]].\n- Before a release, follow [[Release checklist]].\n\nAnswer in the style of [[Reply style]].\nSee also [[da";
const SECRET = "A small notes app for iPad (Tauri 2 + React).\n\nDeploy with token sample-not-a-real-token-0000\n\n- Run the tests with the steps in [[Test commands]].";

const state = location.hash.slice(1) || "view";
const Close = <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M5 5l8 8M13 5l-8 8" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" /></svg>;

function View() {
  return <>
    <NoteHead folder="demo-app" where={N.followsFolder} title="demo-app overview" onBack={no} onEdit={no} onAccess={no} onMore={no}
      menu={state === "menu" ? <NoteMenu onDelete={no} /> : undefined} />
    <SeenBy seen={[{ agent: "default", level: "always" }]} bots={BOTS} />
    <NoteBody>
      <p>A small notes app for iPad (Tauri 2 + React). It runs in portrait and landscape and saves on the device.</p>
      <ul>
        <li>Run the tests with the steps in <WikiLink title="Test commands" onOpen={no} />.</li>
        <li>Tables and fields are in <WikiLink title="Data model" onOpen={no} />.</li>
        <li>Before a release, follow <WikiLink title="Checklist v2" missing onCreate={no} /></li>
      </ul>
      <p>Answer in the style of <WikiLink title="Reply style" onOpen={no} />. Pasted from a web page: <UnsafeLink text="click to fix" /></p>
      <BlockedImage src="img.example.com/diagram.png" />
    </NoteBody>
    <Backlinks title="demo-app overview" onOpen={no}
      linked={[{ note: by("d"), snippet: "… run these after every change to demo-app overview …" }, { note: by("b"), snippet: "… read demo-app overview before a review …" }]}
      mentions={[{ note: by("e"), snippet: "… the demo-app overview lists the screens …" }]} />
  </>;
}

function Detail() {
  switch (state) {
    case "new":
      return <>
        <NoteHead folder="demo-app" where={N.notShared} title="Release checklist" onBack={no} onEdit={no} onMore={no} />
        <UnsharedBanner who="demo-app’s bots: Default (always)." onChoose={no} />
        <NoteBody><ol><li>Run the steps in <WikiLink title="Test commands" onOpen={no} />.</li><li>Bump the version.</li><li>Write release notes.</li></ol></NoteBody>
        <Backlinks title="Release checklist" onOpen={no} linked={[{ note: by("c"), snippet: "… follow Release checklist …" }]} mentions={[]} />
      </>;
    case "edit": case "link": case "refused": case "error": case "saving":
      return <>
        <NoteCrumb folder="demo-app" where={N.editing} onBack={no} />
        <NoteEditor title="demo-app overview" text={state === "refused" ? SECRET : DRAFT} size={930} saving={state === "saving"} onTitle={no} onText={no} onCancel={no} onSave={no} onRetry={no}
          error={state === "refused" ? { kind: "note_secret_detected", message: "", field: "text" } : state === "error" ? { kind: "note_io", message: "" } : null}
          picker={state === "link" ? <LinkPicker query="da" items={[by("e"), by("c")]} active={0} onPick={no} onNew={no} /> : undefined} />
      </>;
    case "access":
      return <AccessView folder="demo-app" count={4} size={3220} bots={BOTS} levels={{ default: "always" }} sent={{ default: "3.2 KB" }} onLevel={no} onBack={no} />;
    case "access3":
      return <AccessView folder="demo-app" count={4} size={3220} onLevel={no} onBack={no}
        bots={[...BOTS, { agent: "b", label: "Sample bot B" }, { agent: "c", label: "Sample bot C" }]}
        levels={{ default: "always", b: "relevant" }} sent={{ default: "3.2 KB", b: N.titlesPreview, c: "—" }} />;
    case "deleted":
      return <NoteDeleted title="Groceries" onUndo={no} />;
    case "suggest":
      return <NoteSuggestCard engine="claude" folder="demo-app" size={190} onDismiss={no} onEdit={no} onAccept={no}
        text={"## Week numbers\nUse ISO weeks (Monday first). 29 Dec 2025 is week 1 of 2026.\nSee [[Test commands]]."} />;
    default:
      return <View />;
  }
}

function Page() {
  const search = state === "search" ? "release" : state === "nomatch" ? "kubernetes" : "";
  const hits = state === "search" ? [{ note: by("f"), snippet: "Run the steps before each release" }, { note: by("c"), snippet: "… Before a release, follow Release checklist …" }] : state === "nomatch" ? [] : null;
  const current = state === "new" ? "f" : state.startsWith("access") || state === "deleted" ? undefined : "c";
  const body = state === "empty" ? <NotesEmpty onNew={no} />
    : state === "loaderror" || state === "indexing" ? <NotesLoadError onRetry={no} why={state === "indexing" ? N.error.note_indexing : undefined} />
    : <NotesSplit show={state === "list" || state === "search" || state === "nomatch" ? "list" : "note"}
        list={<NoteList folders={FOLDERS} total={NOTES.length} current={current} query={search} hits={hits} onQuery={no} onOpen={no} onNew={no} onFolder={no} />}>
        <Detail />
      </NotesSplit>;
  return (
    <section className="pane notes-pane" aria-label={N.page}>
      <header>
        <h1><Mark />{T.app}</h1><span className="chat-name">{N.page}</span>
        <button type="button" className="icon notes-close" aria-label={N.close}>{Close}</button>
      </header>
      {body}
    </section>
  );
}

createRoot(document.getElementById("root")!).render(<Page />);
