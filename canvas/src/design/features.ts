import { useEffect, useState } from "react";
import { fetchFeature, fetchFeatures, fetchMockup, type Feature, type TicketStatus } from "../api";
import { poll } from "../poll";

export const STATUS_WORDS: Record<TicketStatus, string> = {
  "to-do": "To do", working: "Working", review: "Review", "needs-you": "Needs you", paused: "Paused", done: "Done",
};

export const isDrawing = (feature: Feature) => Object.values(feature.mockups).some((mockup) => mockup.name === "drawing");
const isBusy = (feature: Feature) => feature.busy !== null || isDrawing(feature) || (feature.stage.name === "building" && !feature.stage.whole);
const isWaiting = (feature: Feature) => feature.stage.name === "building" && feature.progress.every(({ status }) => ["needs-you", "paused", "done"].includes(status));

export function useFeatures() {
  const [features, setFeatures] = useState<Feature[]>();
  const [error, setError] = useState<string>();
  const every = features?.some((feature) => isBusy(feature) && !isWaiting(feature)) ? 1500 : 8000;
  useEffect(() => poll(fetchFeatures, (all) => { setFeatures(all); setError(undefined); }, (reason) => setError(reason.message), every), [every]);
  const replace = (feature: Feature) => setFeatures((all) => (
    all?.some(({ id }) => id === feature.id) ? all.map((old) => (old.id === feature.id ? feature : old)) : [feature, ...(all ?? [])]
  ));
  const remove = (id: string) => setFeatures((all) => all?.filter((feature) => feature.id !== id));
  return { features, error, replace, remove, refresh: (id: string) => fetchFeature(id).then(replace) };
}
export type FeatureStore = ReturnType<typeof useFeatures>;

/** A drawn page and its size in pixels. */
export type Sketch = { page: string; width: number; height: number };

function read(page: string): Sketch {
  const [, width, height] = /<!-- (\d+)x(\d+) -->/.exec(page) ?? [];
  return { page, width: Number(width) || 1280, height: Number(height) || 800 };
}

/** The finished mockups of a feature, by block id. A file never changes, so each is loaded once. */
export function useSketches(feature: Feature | undefined): ReadonlyMap<string, Sketch> {
  const [loaded, setLoaded] = useState<ReadonlyMap<number, Sketch>>(new Map());
  const ready = Object.entries(feature?.mockups ?? {}).flatMap(([block, mockup]) => (mockup.name === "ready" ? [{ block, file: mockup.file }] : []));
  const key = JSON.stringify(ready);
  const id = feature?.id;
  useEffect(() => {
    if (!id) return;
    for (const { file } of JSON.parse(key) as { file: number }[]) {
      if (!loaded.has(file)) fetchMockup(id, file).then((page) => setLoaded((old) => new Map(old).set(file, read(page))), () => { /* The block says that it has no drawing. */ });
    }
  }, [id, key]);
  const [found, setFound] = useState<ReadonlyMap<string, Sketch>>(new Map());
  useEffect(() => {
    const all = JSON.parse(key) as { block: string; file: number }[];
    setFound(new Map(all.flatMap(({ block, file }) => { const sketch = loaded.get(file); return sketch ? [[block, sketch]] : []; })));
  }, [key, loaded]);
  return found;
}
