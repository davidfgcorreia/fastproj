import { useEffect, useState } from "react";
import { fetchComponentPicture, fetchGallery, type Gallery, makeGallery, type Picture } from "./api";

export type Drawn = Picture & { url: string };

/** What the components look like in the running app, by block id. The first visit after a commit takes the pictures, unless `mayStart` is false. */
export function useGallery(mayStart = true) {
  const [gallery, setGallery] = useState<Gallery>();
  const [drawn, setDrawn] = useState<ReadonlyMap<string, Drawn>>(new Map());
  const [error, setError] = useState<string>();
  const [round, setRound] = useState(0);
  const start = () => makeGallery().then(() => setRound((round) => round + 1), (reason: Error) => setError(reason.message));

  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    let isCurrent = true;
    const look = () => fetchGallery().then((gallery) => {
      if (!isCurrent) return;
      setGallery(gallery);
      if (gallery.is_running) timer = setTimeout(look, 1500);
      else if (!gallery.pictures && !gallery.problem && gallery.can_run && mayStart) void start();
    }, (reason: Error) => isCurrent && setError(reason.message));
    void look();
    return () => { isCurrent = false; clearTimeout(timer); };
  }, [round]);

  const pictures = gallery?.is_running ? undefined : gallery?.pictures;
  useEffect(() => {
    if (!pictures) return;
    let isCurrent = true;
    const urls: string[] = [];
    const files = [...new Set(Object.values(pictures).map(({ file }) => file))];
    // Every request needs the key, so an address alone is not enough for an image.
    void Promise.all(files.map(async (file) => {
      const url = URL.createObjectURL(await fetchComponentPicture(file));
      urls.push(url);
      return [file, url] as const;
    })).then((loaded) => {
      if (!isCurrent) return;
      const byFile = new Map(loaded);
      setDrawn(new Map(Object.entries(pictures).map(([id, picture]) => [id, { ...picture, url: byFile.get(picture.file) ?? "" }])));
    }, (reason: Error) => isCurrent && setError(reason.message));
    return () => { isCurrent = false; for (const url of urls) URL.revokeObjectURL(url); };
  }, [pictures]);

  return { drawn, gallery, error, start };
}
