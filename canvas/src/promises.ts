import type { Known, Proof } from "./api";

export type Standing = "proven" | "broken" | "open" | "unknown";

/** What to tell about a promise first. `isCurrent` is false when the code changed after the proof. */
export function standingOf(proof: Proof | null, isCurrent: boolean): { standing: Standing; words: string } {
  if (!proof) return { standing: "unknown", words: "Not checked yet" };
  if (!isCurrent) return { standing: "unknown", words: "The code changed since it was checked" };
  switch (proof.verdict) {
    case "broken": return { standing: "broken", words: "Not true" };
    case "open": return { standing: "open", words: "Not proven" };
    case "failed": return { standing: "open", words: "Could not be checked" };
    case "no-prover": return { standing: "unknown", words: "The prover is missing" };
    case "proven": return isWeak(proof) ? { standing: "open", words: "Proven, but says too little" } : { standing: "proven", words: "Proven" };
  }
}

/** It still holds after every mistake in the code. */
export const isWeak = ({ verdict, mistakes }: Proof) => verdict === "proven" && mistakes.length > 0 && mistakes.every((mistake) => !mistake.is_noticed);

const ORDER: Standing[] = ["broken", "open", "unknown", "proven"];

/** What needs somebody comes first. */
export const inOrder = (promises: Known[]) => {
  const place = ({ proof, is_current }: Known) => ORDER.indexOf(standingOf(proof, is_current).standing);
  return [...promises].sort((a, b) => place(a) - place(b));
};

/** The promises about the code of a block. */
export const about = (promises: Known[], places: { file: string; line: number; end: number }[]) => promises.filter((promise) => (
  promise.about.some(({ location, end }) => places.some((place) => place.file === location.file && location.line <= place.end && end >= place.line))
));
