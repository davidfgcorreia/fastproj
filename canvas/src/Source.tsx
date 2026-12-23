import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { type Excerpt, fetchExcerpt, type Location } from "./api";

/** The whole file, scrolled to the code in question. `end` is the last line of it. */
export function Source({ title, location, end, isWhole }: { title: string; location: Location; end?: number; /** The file is meant, and no line of it. */ isWhole?: boolean }) {
  const box = useRef<HTMLPreElement>(null);
  const [excerpt, setExcerpt] = useState<Excerpt>();
  const [error, setError] = useState<string>();
  const { file, line } = location;
  useEffect(() => {
    let isCurrent = true;
    fetchExcerpt({ file, line }).then(
      (value) => isCurrent && setExcerpt(value),
      (reason: Error) => isCurrent && setError(reason.message),
    );
    return () => { isCurrent = false; };
  }, [file, line]);
  useLayoutEffect(() => {
    const mark = box.current?.querySelector<HTMLElement>(".proof");
    if (box.current && mark) box.current.scrollTop += mark.getBoundingClientRect().top - box.current.getBoundingClientRect().top - 2 * mark.offsetHeight;
  }, [excerpt]);
  return (
    <figure className="source">
      <figcaption><strong>{title}</strong><span>{file}{!isWhole && `:${line}${end && end > line ? `–${end}` : ""}`}</span></figcaption>
      {error && <p role="alert">{error}</p>}
      <pre ref={box} tabIndex={0} aria-label={`Code of ${title}`}>
        {excerpt?.lines.map((text, index) => {
          const number = excerpt.start + index;
          return <code key={number} className={isWhole ? undefined : number === line ? "proof" : end && number > line && number <= end ? "within" : undefined}><i>{number}</i>{text}{"\n"}</code>;
        })}
      </pre>
    </figure>
  );
}
