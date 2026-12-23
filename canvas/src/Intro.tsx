import { type ReactNode, useState } from "react";
import { Scene, type SceneName } from "./Scene";

const KEY = "fastproj-known-pages";
const known = () => new Set((localStorage.getItem(KEY) ?? "").split(" "));

/** What a page is for and how it goes, until the user knows it. */
export function Intro({ scene, title, children, steps, note, isShort = false }: { /** The page has something to show, which matters more. */ isShort?: boolean; scene: SceneName; title: string; children: ReactNode; /** What happens, in order. */ steps: [string, string][]; note?: ReactNode }) {
  const [choice, setChoice] = useState<boolean | undefined>(() => (known().has(scene) ? false : undefined));
  const isOpen = choice ?? !isShort;
  const toggle = () => {
    const pages = known();
    if (isOpen) pages.add(scene); else pages.delete(scene);
    localStorage.setItem(KEY, [...pages].join(" ").trim());
    setChoice(!isOpen);
  };
  return (
    <div className="intro" data-open={isOpen}>
      <div className="says"><h1>{title}</h1><p>{children}</p></div>
      <Scene name={scene} />
      {isOpen && <ol className="how">{steps.map(([name, text]) => <li key={name}><b>{name}</b><span>{text}</span></li>)}</ol>}
      <p className="foot">{note && isOpen && <span>{note}</span>}<button className="link" aria-expanded={isOpen} onClick={toggle}>{isOpen ? "I know this, make it small" : "How this works"}</button></p>
    </div>
  );
}
