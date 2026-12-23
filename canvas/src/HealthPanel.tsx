import { useState } from "react";
import type { Circle, FileHealth, Health, Run } from "./api";
import type { Mark } from "./marks";
import { TaskForm } from "./TaskForm";

const FIRST = 6;
const MOST_AT_ONCE = 3;
const nameOf = (path: string) => path.split("/").at(-1) ?? path;

/** What the map says about each file. */
export const marksFrom = ({ files }: Health): Map<string, Mark[]> => new Map(files.map((file) => [`module:${file.file}`, [
  ...(file.is_busy ? ["busy" as const] : []), ...(file.is_untested ? ["untested" as const] : []), ...(file.is_unused ? ["unused" as const] : []),
]]));

const history = ({ changes, fixes }: FileHealth) => `${changes} ${changes === 1 ? "change" : "changes"} in six months${fixes > 0 ? `, ${fixes} to fix something` : ""}`;

function describe(circle: Circle) {
  return [...circle.folders, circle.folders[0] ?? ""].map(nameOf).join(" → ");
}

function Files({ title, about, files, note, onChoose }: { title: string; about: string; files: FileHealth[]; note: (file: FileHealth) => string; onChoose: (file: string) => void }) {
  const [showsAll, setShowsAll] = useState(false);
  if (files.length === 0) return null;
  return (
    <>
      <h3>{title} · {files.length}</h3>
      <p className="quiet">{about}</p>
      <ul>{(showsAll ? files : files.slice(0, FIRST)).map((file) => (
        <li key={file.file}><button title={file.file} onClick={() => onChoose(file.file)}>{nameOf(file.file)}<small className="quiet">{note(file)}</small></button></li>
      ))}</ul>
      {!showsAll && files.length > FIRST && <button className="action" onClick={() => setShowsAll(true)}>Show {files.length - FIRST} more</button>}
    </>
  );
}

function Circles({ circles, onChoose, onStarted }: { circles: Circle[]; onChoose: (file: string) => void; onStarted: (run: Run) => void }) {
  const [asking, setAsking] = useState<number>();
  const [showsAll, setShowsAll] = useState(false);
  if (circles.length === 0) return null;
  const goal = (circle: Circle) => `These folders use each other in a circle, so none of them can be understood or changed on its own:\n${circle.folders.map((folder) => `- ${folder}`).join("\n")}\n\nOpen the circle by removing these uses. Move the shared code to where both sides can use it, or turn the use around:\n${circle.closing.map(({ from, to, location }) => `- ${from}:${location.line} uses ${to}`).join("\n")}\n\nWhat the app does must stay the same.`;
  return (
    <>
      <h3>Folders that use each other in a circle · {circles.length}</h3>
      <p className="quiet">To open a circle, only the uses below have to go.</p>
      {(showsAll ? circles : circles.slice(0, FIRST)).map((circle, index) => (
        <details key={circle.folders.join(" ")}>
          <summary title={circle.folders.join(" → ")}>{describe(circle)}</summary>
          <ul>{circle.closing.map(({ from, to, location }) => (
            <li key={`${from} ${to}`}><button onClick={() => onChoose(from)}>{nameOf(from)} <em>uses</em> {nameOf(to)}<small className="quiet">{from}:{location.line}</small></button></li>
          ))}</ul>
          {asking === index
            ? <TaskForm title={`Open the circle ${circle.folders.map(nameOf).join(", ")}`} goal={goal(circle)} onStarted={onStarted} onCancel={() => setAsking(undefined)} />
            : <p><button className="action" onClick={() => setAsking(index)}>Let an agent open it</button></p>}
        </details>
      ))}
      {!showsAll && circles.length > FIRST && <button className="action" onClick={() => setShowsAll(true)}>Show {circles.length - FIRST} more</button>}
    </>
  );
}

const testGoal = (files: string[]) => `No test reaches ${files.length === 1 ? files[0] : `these files:\n${files.map((file) => `- ${file}`).join("\n")}`}\n\nWrite tests for what their users can notice, in the way this project already writes tests. Cover the normal use, the edges, and what happens when something goes wrong. Do not change what the code does. If you find a bug, leave it, and say what it is.`;

/** One agent for the files where a mistake is most likely. The list comes with the most urgent first. */
function MissingTests({ files, onStarted }: { files: FileHealth[]; onStarted: (run: Run) => void }) {
  const [isAsking, setIsAsking] = useState(false);
  const chosen = files.filter((file) => file.is_untested && !file.is_unused).slice(0, MOST_AT_ONCE).map(({ file }) => file);
  if (chosen.length === 0) return null;
  if (isAsking) return <TaskForm title={`Test ${chosen.map(nameOf).join(", ")}`} goal={testGoal(chosen)} testsFor={chosen} onStarted={onStarted} onCancel={() => setIsAsking(false)} />;
  return (
    <div className="panel-offer">
      <p>{chosen.length === 1 ? "The riskiest file without a test is" : `The ${chosen.length} riskiest files without a test are`} {chosen.map(nameOf).join(", ")}.</p>
      <button className="action primary" onClick={() => setIsAsking(true)}>Let an agent write the tests</button>
    </div>
  );
}

export function HealthPanel({ health: { files, circles }, onChoose, onStarted }: { health: Health; onChoose: (file: string) => void; onStarted: (run: Run) => void }) {
  if (files.length + circles.length === 0) return <p>Nothing stands out. Every file is used and reached by a test, and no folders use each other in a circle.</p>;
  const lines = ({ lines }: FileHealth) => `${lines} lines`;
  return (
    <>
      <p>The marks on the map show the same. Click a file to read it, or to let an agent take care of it.</p>
      <MissingTests files={files} onStarted={onStarted} />
      <Files title="Changes often, and no test reaches it" about="Start here. A mistake is most likely in these." files={files.filter((file) => file.is_busy && file.is_untested)} note={history} onChoose={onChoose} />
      <Files title="Changes often" about="Among the tenth of your files that change the most." files={files.filter((file) => file.is_busy && !file.is_untested)} note={history} onChoose={onChoose} />
      <Circles circles={circles} onChoose={onChoose} onStarted={onStarted} />
      <Files title="Nothing uses it" about="No other file uses it or names it. Check before you delete it." files={files.filter((file) => file.is_unused)} note={lines} onChoose={onChoose} />
      <Files title="No test reaches it" about="No test loads it, not even through another file. Tests that open the app in a browser are not counted." files={files.filter((file) => file.is_untested && !file.is_busy).sort((a, b) => b.lines - a.lines)} note={lines} onChoose={onChoose} />
    </>
  );
}

/** What to know about one file, and what an agent can do about it. */
export function OwnHealth({ file, health, onStarted }: { file: string; health: Health; onStarted: (run: Run) => void }) {
  const [task, setTask] = useState<{ title: string; goal: string; testsFor?: string[] }>();
  const own = health.files.find((other) => other.file === file);
  if (!own) return <p>Nothing stands out about this file.</p>;
  const name = nameOf(file);
  if (task) return <TaskForm {...task} onStarted={onStarted} onCancel={() => setTask(undefined)} />;
  return (
    <>
      <ul className="todo">
        {own.is_busy && <li>It changes often: {history(own)}.</li>}
        {own.is_untested && <li>No test reaches it.</li>}
        {own.is_unused && <li>No other file uses it or names it.</li>}
      </ul>
      <p className="row left">
        {own.is_unused && <button className="action" onClick={() => setTask({ title: `Remove ${name}`, goal: `Nothing seems to use ${file}. Make sure of that: look for places that load it by a computed name, by a convention of the framework, or from a script. If nothing uses it, delete it together with what only it needed. If something does, leave it and say what.` })}>Remove it</button>}
        {own.is_untested && !own.is_unused && <button className="action" onClick={() => setTask({ title: `Test ${name}`, goal: testGoal([file]), testsFor: [file] })}>Write tests for it</button>}
        {own.is_busy && <button className="action" onClick={() => setTask({ title: `Make ${name} easier to change`, goal: `${file} had ${history(own)}. Find out why it changes so often, for example because it does several things at once, and split or simplify it so that the next change touches less. What the app does must stay the same, and every place that uses it must keep working.` })}>Make it easier to change</button>}
      </p>
    </>
  );
}
