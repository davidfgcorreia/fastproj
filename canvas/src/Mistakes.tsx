import type { Mistake } from "./api";

/** Says whether new tests are worth something. The ones that nobody noticed come first. */
export function Mistakes({ mistakes, onOpenFile }: { mistakes: Mistake[]; onOpenFile: (file: string) => void }) {
  const list = (all: Mistake[]) => (
    <ul className="mistakes">{all.map(({ file, line, was, now }) => (
      <li key={`${file}:${line}`}>
        <button className="link" onClick={() => onOpenFile(file)}>{file}:{line}</button>
        <code>{was}</code><code>{now}</code>
      </li>
    ))}</ul>
  );
  const missed = mistakes.filter((mistake) => !mistake.is_noticed);
  const noticed = mistakes.filter((mistake) => mistake.is_noticed);
  return (
    <>
      <h3>What the new tests notice</h3>
      <p>fastproj made {mistakes.length} small mistakes in the code, one at a time. The tests noticed {noticed.length}.</p>
      {missed.length > 0 && <><p className="quiet">Nothing failed with these, the code first and the mistake below it:</p>{list(missed)}</>}
      {noticed.length > 0 && <details><summary>{noticed.length} noticed</summary>{list(noticed)}</details>}
    </>
  );
}
