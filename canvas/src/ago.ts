const STEPS = [[60, "minute"], [60, "hour"], [24, "day"], [7, "week"]] as const;

/** `time` is in milliseconds since 1970. */
export function ago(time: number, now = Date.now()): string {
  let value = (now - time) / 1000;
  let unit: string | undefined;
  for (const [size, name] of STEPS) {
    if (value < size) break;
    value /= size;
    unit = name;
  }
  const whole = Math.floor(value);
  return unit ? `${whole} ${unit}${whole === 1 ? "" : "s"} ago` : "just now";
}
