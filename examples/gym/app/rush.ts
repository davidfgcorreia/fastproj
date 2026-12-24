// 200 people press Book in the running app, over the network. Starts the app again each time, so only use it on a try.
const at = `http://127.0.0.1:${process.env.PORT ?? 7760}/api/do`;
const post = async (body: object) => (await fetch(at, { method: "POST", body: JSON.stringify(body) })).json();
const waits_ms: number[] = [];
let booked = 0;
for (let round = 0; round < 5; round++) {
  await post({ what: "restart" });
  await Bun.sleep(1000);
  const start = performance.now();
  const answers = await Promise.all(Array.from({ length: 200 }, (_, index) => post({ what: "book", class: 5, member: 1001 + index })));
  waits_ms.push(Math.round(performance.now() - start));
  booked = Math.max(booked, answers.filter(({ answer }) => answer === "booked").length);
  if (answers.some(({ answer }) => answer !== "booked" && answer !== "waiting")) throw new Error("somebody got no answer");
}
const seen = { cpus: Number(process.env.CPUS ?? 2), app_cpus: Number(process.env.APP_CPUS ?? 0) || null, booked, places: 20, waits_ms };
await Bun.write(`${import.meta.dir}/../rush.json`, `${JSON.stringify(seen)}\n`);
console.log(seen);
