// The thin version: every rule is in the database, and this only passes on what people do.
import { SQL } from "bun";

const { DB_PORT, PORT = "7760" } = process.env;
const at = (user: string, password: string) => `postgres://${user}:${password}@127.0.0.1:${DB_PORT}/postgres`;
const owner = new SQL(at("postgres", "check"), { max: 1 });
const db = new SQL(at("app", "app"), { max: 20 });
const GYM = "1"; // There is no sign-in yet, so there is one gym, and the page says who you are.
const seed = async () => { await owner.file(`${import.meta.dir}/seed.sql`).simple(); };
const [{ isNew }] = await owner`select to_regclass('gym') is null as "isNew"`;
if (isNew) { await owner.file(`${import.meta.dir}/../schema.sql`).simple(); await seed(); }

const inGym = <T>(work: (tx: any) => Promise<T>): Promise<T> => db.begin(async (tx) => { await tx`select set_config('app.gym', ${GYM}, true)`; return work(tx); }) as Promise<T>;

const look = (member: number) => inGym(async (tx) => {
  const classes = await tx`select c.id, c.name, c.coach, c.starts_at, c.minutes, c.places, c.taken, b.state, b.offered_until,
      (select count(*)::int from booking w where w.class_id = c.id and w.state = 'waiting') as waiting,
      (select count(*)::int from booking w where w.class_id = c.id and w.state = 'waiting' and w.id <= b.id) as position
    from class c left join booking b on b.class_id = c.id and b.member_id = ${member} order by c.starts_at`;
  const people = await tx`select b.class_id, b.member_id, m.name, b.state, b.offered_until from booking b join member m on m.gym_id = b.gym_id and m.id = b.member_id
    where b.state in ('booked', 'offered', 'waiting', 'came') order by array_position(array['booked', 'came', 'offered', 'waiting'], case when b.state = 'came' then 'booked' else b.state end), b.id`;
  const [left] = await tx`select coalesce((select amount from credit where member_id = ${member}), 0)::int as bought, (select count(*)::int from booking where member_id = ${member} and state = 'booked') as planned`;
  const members = await tx`select id, name from member where id < 1000 order by id`;
  return { now: Date.now(), gym: (await tx`select name from gym where id = ${GYM}::int`)[0].name, classes, people, members, ...left };
});

const whole = (value: unknown) => { if (typeof value !== "number" || !Number.isInteger(value) || value < 0 || value > 1e9) throw new Error("a number is missing"); return value; };
type Asked = { what?: string; class?: unknown; member?: unknown; payment?: unknown };
const act = async ({ what, ...asked }: Asked): Promise<{ answer: unknown; ms?: number }> => {
  if (what === "restart") { await seed(); return { answer: "restarted" }; }
  if (what === "buy") {
    // Stripe is not connected. This is what it would report after a payment.
    const member = whole(asked.member), payment = String(asked.payment).slice(0, 80);
    return { answer: await inGym(async (tx) => (await tx`select paid(${payment}, 1, ${member}, 10) as answer`)[0].answer) };
  }
  const id = whole(asked.class);
  if (what === "rush") {
    const start = performance.now();
    const answers = await Promise.all(Array.from({ length: 200 }, (_, index) => act({ what: "book", class: id, member: 1001 + index })));
    const count = (answer: string) => answers.filter((it) => it.answer === answer).length;
    return { answer: { booked: count("booked"), waiting: count("waiting") }, ms: Math.round(performance.now() - start) };
  }
  if (what === "expire") { await owner`update booking set offered_until = now() where class_id = ${id} and state = 'offered'`; await sweep(); return { answer: "expired" }; }
  const member = whole(asked.member);
  const answer = await inGym(async (tx) => {
    if (what === "book") return tx`select book(${id}, ${member}) as answer`;
    if (what === "confirm") return tx`select confirm(${id}, ${member}) as answer`;
    if (what === "cancel") return tx`select cancel(${id}, ${member}) as answer`;
    if (what === "came" || what === "not-came") return tx`select mark(${id}, ${member}, ${what === "came"}) as answer`;
    throw new Error("unknown action");
  });
  return { answer: answer[0].answer };
};

/** Offers that ran out go on to the next person, also when nobody opens the app. */
const sweep = () => inGym(async (tx) => { for (const { id } of await tx`select distinct class_id as id from booking where state = 'offered' and offered_until <= clock_timestamp() order by 1`) { await tx`select lock_class(${id})`; await tx`select settle(${id})`; } });
setInterval(() => sweep().catch((error) => console.error("sweep:", error.message)), 2000);

const page = (file: string) => new Response(Bun.file(`${import.meta.dir}/${file}`), { headers: { "cache-control": "no-store" } });
const server = Bun.serve({
  hostname: "127.0.0.1", port: Number(PORT), idleTimeout: 60,
  async fetch(request) {
    const url = new URL(request.url);
    // Other websites in the same browser cannot use it.
    if (!["127.0.0.1", "localhost"].includes(url.hostname) || (request.headers.has("origin") && request.headers.get("origin") !== url.origin)) return new Response("not from here", { status: 403 });
    try {
      if (request.method === "POST" && url.pathname === "/api/do") return Response.json(await act(await request.json()));
      if (url.pathname === "/api/look") return Response.json(await look(whole(Number(url.searchParams.get("member")))));
    } catch (error) { return Response.json({ error: (error as Error).message }, { status: 400 }); }
    return url.pathname === "/" ? page("index.html") : url.pathname === "/decisions" ? page("../gym.html") : new Response("nothing here", { status: 404 });
  },
});
console.log(`Open ${server.url}`);
