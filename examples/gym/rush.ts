// How long the last of 200 people waits when all of them want the same class at once.
import { SQL } from "bun";

const db = new SQL(`postgres://postgres:check@127.0.0.1:${process.env.PORT}/postgres`, { max: 20 });
await db.file(`${import.meta.dir}/schema.sql`).simple();
await db`insert into gym values (1, 'North')`;
await Promise.all(Array.from({ length: 20 }, () => db`select pg_sleep(0.5)`));
const waits: number[] = [];
for (let id = 1; id <= 5; id++) {
  await db`insert into class values (${id}, 1, now(), 20)`;
  const start = performance.now();
  await Promise.all(Array.from({ length: 200 }, (_, member) => db`select book(${id}, ${member})`));
  waits.push(Math.round(performance.now() - start));
  await Bun.sleep(1000);
}
const seen = { cpus: Number(process.env.CPUS ?? 4), memory: process.env.MEMORY ?? "1g", waits_ms: waits };
await Bun.write(`${import.meta.dir}/rush.json`, `${JSON.stringify(seen)}\n`);
console.log(seen);
await db.close();
