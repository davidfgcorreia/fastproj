import { useEffect, useMemo, useState } from "react";
import { fetchHealth, type Graph, type GraphNode, type Health, type Run } from "./api";
import { Find } from "./Find";
import { folderMap, folderOf } from "./folders";
import type { Drawn } from "./gallery";
import { HealthPanel, heatOf, marksFrom, mostUrgent, OwnHealth } from "./HealthPanel";
import { useLivePages } from "./live";
import { MapCanvas } from "./MapCanvas";
import type { Area, Selection } from "./selection";
import { Source } from "./Source";
import { useBack } from "./useBack";

const NO_PICTURES: ReadonlyMap<string, Drawn> = new Map();
const noApp = () => Promise.reject(new Error("Files have no pages to show."));
const FIRST = 8;
const nameOf = (file: string) => file.split("/").at(-1) ?? file;

function List({ title, rows, empty, isTop, onChoose }: { title: string; /** Only the first of many. */ isTop?: boolean; rows: { id: string; name: string; note: string }[]; empty: string; onChoose: (id: string) => void }) {
  const [showsAll, setShowsAll] = useState(false);
  return (
    <>
      <h3>{title}{rows.length > 0 && !isTop && ` · ${rows.length}`}</h3>
      {rows.length === 0 && <p className="quiet">{empty}</p>}
      <ul>{(showsAll ? rows : rows.slice(0, FIRST)).map(({ id, name, note }) => <li key={id}><button onClick={() => onChoose(id)}>{name}<small className="quiet">{note}</small></button></li>)}</ul>
      {!showsAll && rows.length > FIRST && <button className="action" onClick={() => setShowsAll(true)}>Show {rows.length - FIRST} more</button>}
    </>
  );
}

/** The code as a map of folders. A box is a folder, and the arrows say which folders it uses. */
export function FilesView({ graph, block, showsHealth, onStarted }: { graph: Graph; /** The file to go to first. */ block: string | undefined; showsHealth: boolean; onStarted: (run: Run) => void }) {
  const [selection, setSelection] = useState<Selection>();
  const [target, setTarget] = useState<{ ids: string[]; count: number } | undefined>(block ? { ids: [block], count: 1 } : undefined);
  const live = useLivePages(noApp, true);
  const [health, setHealth] = useState<Health>();
  const [error, setError] = useState<string>();
  useEffect(() => {
    if (showsHealth && !health) fetchHealth().then(setHealth, (reason: Error) => setError(reason.message));
  }, [showsHealth, health]);
  const marked = useMemo(() => (showsHealth && health ? marksFrom(health) : undefined), [showsHealth, health]);
  const goTo = (id: string) => {
    setSelection({ type: "node", id });
    setTarget((old) => ({ ids: [id], count: (old?.count ?? 0) + 1 }));
  };
  // The two are pages of their own in the sidebar.
  useEffect(() => { setSelection(undefined); }, [showsHealth]);
  useEffect(() => { if (block) goTo(block); }, [block, showsHealth]);
  const showAll = () => {
    setSelection(undefined);
    setTarget((old) => ({ ids: graph.nodes.map(({ id }) => id), count: (old?.count ?? 0) + 1 }));
  };
  useBack(showAll);
  const { byId, uses, usedBy } = useMemo(() => {
    const [uses, usedBy] = [new Map<string, string[]>(), new Map<string, string[]>()];
    for (const { from, to } of graph.links) {
      uses.set(from, [...(uses.get(from) ?? []), to]);
      usedBy.set(to, [...(usedBy.get(to) ?? []), from]);
    }
    return { byId: new Map(graph.nodes.map((node) => [node.id, node])), uses, usedBy };
  }, [graph]);
  const rows = (ids: string[], note: (node: GraphNode) => string) => ids.flatMap((id) => {
    const node = byId.get(id);
    return node ? [{ id, name: nameOf(node.label), note: note(node) }] : [];
  });
  const folder = (node: GraphNode) => folderOf(node.label) || "Top folder";
  const lines = (node: GraphNode) => `${node.end} lines · ${folder(node)}`;
  const largest = (ids: string[]) => [...ids].sort((a, b) => (byId.get(b)?.end ?? 0) - (byId.get(a)?.end ?? 0));
  const mostUsed = useMemo(() => [...usedBy].sort((a, b) => b[1].length - a[1].length).slice(0, FIRST).map(([id]) => id), [usedBy]);
  const users = (id: string) => usedBy.get(id)?.length ?? 0;
  // The files to begin with are as red as it gets, so that the map and the list say the same.
  const heat = useMemo(() => {
    if (!showsHealth || !health) return undefined;
    const first = new Set(mostUrgent(health.files, (file) => users(`module:${file}`)));
    return new Map(health.files.map((file) => [`module:${file.file}`, first.has(file) ? 1 : Math.min(0.9, heatOf(file))]));
  }, [showsHealth, health, usedBy]);

  const file = selection?.type === "node" ? byId.get(selection.id) : undefined;
  const area = selection?.type === "area" ? selection : undefined;
  const outside = ({ blocks }: Area, next: Map<string, string[]>) => {
    const own = new Set(blocks);
    return [...new Set(blocks.flatMap((id) => next.get(id) ?? []))].filter((id) => !own.has(id));
  };
  return (
    <main>
      <section className="framed" aria-label="Map of the files">
        <div className="bar">
          <Find graph={graph} what="file" onChoose={goTo} />
          <button className="action" onClick={showAll}>Whole project</button>
        </div>
        {graph.nodes.length > 0
          ? <MapCanvas key={String(showsHealth)} name={showsHealth ? "health" : "files"} graph={graph} drawn={NO_PICTURES} live={live} selection={selection} onSelect={setSelection} target={target} marked={marked} heat={heat} arrange={folderMap} onArea={(area) => setSelection({ type: "area", ...area })} />
          : <p className="message">No source files found.</p>}
      </section>
      <aside key={selection && JSON.stringify([selection.type, file?.id, area?.id])}>
        {file ? <>
          {showsHealth && <button className="action" onClick={showAll}>Back to the list</button>}
          <p className="kind">{folder(file)}</p>
          <h2>{nameOf(file.label)}</h2>
          {showsHealth && health && <OwnHealth file={file.location.file} health={health} onStarted={onStarted} />}
          <Source isWhole title={`${file.end} lines`} location={file.location} />
          <List title="Used by" rows={rows(usedBy.get(file.id) ?? [], folder)} empty="No other file uses it." onChoose={goTo} />
          <List title="Uses" rows={rows(uses.get(file.id) ?? [], folder)} empty="It uses no other file." onChoose={goTo} />
        </> : area ? <>
          <p className="kind">Folder</p>
          <h2>{area.place}</h2>
          <List title="Files, largest first" rows={rows(largest(area.blocks), (node) => `${node.end} lines`)} empty="" onChoose={goTo} />
          <List title="Files elsewhere that use it" rows={rows(outside(area, usedBy), folder)} empty="Nothing outside uses it." onChoose={goTo} />
          <List title="Files elsewhere that it uses" rows={rows(outside(area, uses), folder)} empty="It uses nothing outside." onChoose={goTo} />
        </> : showsHealth ? <>
          <h2>Where the code needs care</h2>
          {error && <p role="alert">{error}</p>}
          {!health && !error && <p role="status">Reading the code and its history…</p>}
          {health && <HealthPanel health={health} usersOf={(file) => users(`module:${file}`)} onChoose={(file) => goTo(`module:${file}`)} onStarted={onStarted} />}
        </> : <>
          <h2>Your folders as a map</h2>
          <p>Each box is a folder. Point at one to see which folders it uses and which use it. Click it to see its files, and click a file to read it.</p>
          <List isTop title="Most used files" rows={rows(mostUsed, (node) => `used by ${users(node.id)} ${users(node.id) === 1 ? "file" : "files"} · ${folder(node)}`)} empty="No file uses another." onChoose={goTo} />
          <List isTop title="Largest files" rows={rows(largest([...byId.keys()]).slice(0, FIRST), lines)} empty="" onChoose={goTo} />
        </>}
      </aside>
    </main>
  );
}
