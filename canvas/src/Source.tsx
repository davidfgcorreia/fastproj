import { useEffect, useState } from "react";
import { type Excerpt, fetchExcerpt, type Location } from "./api";

export function Source({ title, location }: { title: string; location: Location }) {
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
  return (
    <figure className="source">
      <figcaption><strong>{title}</strong><span>{file}:{line}</span></figcaption>
      {error && <p role="alert">{error}</p>}
      <pre>
        {excerpt?.lines.map((text, index) => {
          const number = excerpt.start + index;
          return <code key={number} className={number === line ? "proof" : undefined}><i>{number}</i>{text}{"\n"}</code>;
        })}
      </pre>
    </figure>
  );
}
