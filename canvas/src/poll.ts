/** Loads now, and again `every` milliseconds after each answer. Returns a function that stops it. */
export function poll<T>(
  load: () => Promise<T>,
  onValue: (value: T) => void,
  onError: (reason: Error) => void,
  every: number | undefined,
): () => void {
  let isStopped = false;
  let timer: number | undefined;
  const step = async () => {
    try {
      const value = await load();
      if (!isStopped) onValue(value);
    } catch (reason) {
      if (!isStopped) onError(reason as Error);
    }
    if (!isStopped && every !== undefined) timer = window.setTimeout(step, every);
  };
  void step();
  return () => {
    isStopped = true;
    window.clearTimeout(timer);
  };
}
