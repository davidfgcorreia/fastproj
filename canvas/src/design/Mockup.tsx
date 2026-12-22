import { useEffect, useRef, useState } from "react";
import type { Sketch } from "./features";

/** Shows a drawn page as a picture. Nothing in it can run, and it cannot be clicked. */
export function Mockup({ sketch: { page, width, height }, label }: { sketch: Sketch; label: string }) {
  const frame = useRef<HTMLDivElement>(null);
  const [scale, setScale] = useState(0);
  useEffect(() => {
    const element = frame.current;
    if (!element) return;
    // The size without the zoom of the map.
    const fit = () => setScale(Math.min(1, element.clientWidth / width, element.clientHeight > 0 ? element.clientHeight / height : 1));
    const observer = new ResizeObserver(fit);
    observer.observe(element);
    fit();
    return () => observer.disconnect();
  }, [width, height]);
  return (
    <div className="mockup" ref={frame} style={{ aspectRatio: `${width} / ${height}` }}>
      <iframe title={`How ${label} will look`} sandbox="" srcDoc={page} tabIndex={-1} style={{ width, height, transform: `scale(${scale})` }} />
    </div>
  );
}
