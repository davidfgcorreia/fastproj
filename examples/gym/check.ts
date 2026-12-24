// Runs the risky decisions of the gym app against a real PostgreSQL. `check.sh` starts one and calls this.
import { SQL } from "bun";

const url = (user: string) => `postgres://${user}:${user === "app" ? "app" : "check"}@127.0.0.1:${process.env.PORT}/postgres`;
const db = new SQL(url("postgres"), { max: 90 });
const PEOPLE = 200;
const PLACES = 20;
/** `breaks` is the way we did not choose. `gap` is a weakness of the way we chose. */
type Expected = "breaks" | "gap";
const results: { decision: string; claim: string; held: boolean; seen: string; expected?: Expected }[] = [];
const note = (decision: string, claim: string, held: boolean, seen: string, expected?: Expected) => results.push({ decision, claim, held, seen, ...(expected && { expected }) });
const all = <T>(count: number, work: (index: number) => Promise<T>) => Promise.all(Array.from({ length: count }, (_, index) => work(index)));

await db.file(`${import.meta.dir}/schema.sql`).simple();
await db`insert into gym values (1, 'North'), (2, 'South')`;
const give = (member: number, amount: number) => db`insert into credit values (1, ${member}, ${amount}) on conflict (gym_id, member_id) do update set amount = ${amount}`;
await db`insert into credit select gym, member, 100000 from generate_series(1, 2) gym, generate_series(0, 300) member`;
let last = 0;
const newClass = async (gym = 1, places = PLACES) => { const id = ++last; await db`insert into class (id, gym_id, starts_at, places) values (${id}, ${gym}, now() + interval '1 day', ${places})`; return id; };
const booked = async (id: number) => Number((await db`select count(*) from booking where class_id = ${id} and state = 'booked'`)[0].count);
await all(90, () => db`select pg_sleep(0.2)`); // Opens all connections first, so that people really arrive together.

// 1. Many people want the last places at the same moment.
const ROUNDS = 25;
let [worst, exact] = [0, 0];
for (let round = 0; round < ROUNDS; round++) {
  const id = await newClass();
  await all(PEOPLE, (member) => db`select book(${id}, ${member})`);
  const [count, waiting] = [await booked(id), Number((await db`select count(*) from booking where class_id = ${id} and state = 'waiting'`)[0].count)];
  worst = Math.max(worst, count);
  if (count === PLACES && waiting === PEOPLE - PLACES) exact += 1;
}
note("places", "A class is never overbooked, and everybody else waits", exact === ROUNDS, `${PEOPLE} people, ${PLACES} places, ${ROUNDS} rounds: at most ${worst} booked, ${exact} rounds exact`);
let naive = 0;
for (let round = 0; round < 5; round++) { const id = await newClass(); await all(PEOPLE, (member) => db`select book_naive(${id}, ${member})`); naive = Math.max(naive, await booked(id)); }
note("places", "The same with count-then-insert", naive <= PLACES, `up to ${naive} booked for ${PLACES} places`, "breaks");

// 2. People cancel, wait and confirm at once. Nobody is lost, and no place stays empty while somebody waits.
const holds = async (id: number) => (await db`select count(*) filter (where state = 'booked')::int as booked, count(*) filter (where state = 'offered')::int as offered, count(*) filter (where state = 'waiting')::int as waiting from booking where class_id = ${id}`)[0];
let bad = 0;
for (let round = 0; round < ROUNDS; round++) {
  const id = await newClass();
  await all(60, (member) => db`select book(${id}, ${member})`);
  await all(150, (index) => (index < 30 ? db`select cancel(${id}, ${index})` : index < 90 ? db`select book(${id}, ${index + 30})` : db`select confirm(${id}, ${index - 90})`));
  const [{ taken, places }] = await db`select taken, places from class where id = ${id}`;
  const { booked, offered } = await holds(id);
  if (taken !== booked + offered || taken !== places) bad += 1;
}
note("offers", "A free place is always held for somebody who waits", bad === 0, `30 cancel, 60 book and 60 confirm at once, ${ROUNDS} rounds: ${bad} rounds with an empty or lost place`);
const stateOf = async (id: number, member: number) => (await db`select state from booking where class_id = ${id} and member_id = ${member}`)[0]?.state;
const say = async (what: "book" | "confirm" | "cancel", id: number, member: number) => Object.values((await db.unsafe(`select ${what}($1, $2)`, [id, member]))[0])[0];
const order = await newClass(1, 1);
for (const member of [1, 2, 3]) await say("book", order, member);
await say("cancel", order, 1);
const [second, third, newcomer] = [await stateOf(order, 2), await stateOf(order, 3), await say("book", order, 4)];
note("offers", "Who waits longest gets the offer, and nobody can jump in", second === "offered" && third === "waiting" && newcomer === "waiting", `the second is ${second}, the third is ${third}, a newcomer is ${newcomer}`);
await db`update booking set offered_until = now() - interval '1 second' where class_id = ${order} and member_id = 2`;
const late = await say("confirm", order, 2);
note("offers", "An offer that ran out goes to the next one", late === "missed" && (await stateOf(order, 3)) === "offered", `confirming late: ${late}, the third is ${await stateOf(order, 3)}`);
const kept = await all(50, () => say("confirm", order, 3));
note("offers", "Confirming makes the place theirs", kept.every((it) => it === "booked") && (await holds(order)).booked === 1, `50 presses, ${(await holds(order)).booked} booking`);

// A class is used when the member comes, not when they book.
const amountOf = async (member: number) => (await db`select amount from credit where gym_id = 1 and member_id = ${member}`)[0].amount;
await give(301, 2);
const three = [await newClass(), await newClass(), await newClass()];
const answers = await Promise.all(three.map((id) => say("book", id, 301)));
note("arrival", "Nobody plans more classes than they have bought", answers.filter((it) => it === "booked").length === 2 && (await amountOf(301)) === 2, `2 bought, 3 booked at once: ${answers.join(", ")}. Still ${await amountOf(301)} left`);
const today = three[answers.indexOf("booked")]!;
const early = Object.values((await db`select mark(${today}, 301, true)`)[0])[0];
await db`update class set starts_at = now() + interval '10 minutes' where id = ${today}`;
await all(20, () => db`select mark(${today}, 301, true)`);
note("arrival", "Coming uses one class, however often it is pressed", early === "too early" && (await amountOf(301)) === 1, `20 presses, from 2 to ${await amountOf(301)}`);
const begun = await newClass();
await say("book", begun, 5);
await db`update class set starts_at = now() + interval '1 second' where id = ${begun}`;
const before = await newClass(); await say("book", before, 5); await db`update class set starts_at = now() + interval '20 seconds' where id = ${before}`;
const inTime = await say("cancel", before, 5);
await Bun.sleep(1100);
const tooLate = await say("cancel", begun, 5);
note("arrival", "Cancelling works until the class begins", inTime === "cancelled" && tooLate === "started", `20 seconds before: ${inTime}. After it began: ${tooLate}`);

const twice = await newClass();
await all(50, () => db`select book(${twice}, 7)`);
note("places", "Pressing the button twice books once", (await booked(twice)) === 1, `50 presses, ${await booked(twice)} booking`);

// 3. The payment service reports the same payment again and again.
const counted = (await all(50, () => db`select paid('evt_1', 1, 999, 10) as is_new`)).filter(([row]: any) => row.is_new).length;
const [{ amount }] = await db`select amount from credit where gym_id = 1 and member_id = 999`;
note("payments", "A payment is counted once", counted === 1 && amount === 10, `reported 50 times, counted ${counted} time, ${amount} credits`);

// 4. A developer forgets to say which gym a query is about.
const other = await newClass(2);
await db`select book(${other}, 1)`;
const app = new SQL(url("app"), { max: 1 });
const forgot = async (gym: string | null) => app.begin(async (tx) => { if (gym) await tx`select set_config('app.gym', ${gym}, true)`; return (await tx`select distinct gym_id from booking`).map((row: any) => row.gym_id); });
const [asSouth, asNobody] = [await forgot("2"), await forgot(null)];
note("gyms", "A forgotten filter shows no other gym", asSouth.join() === "2" && asNobody.length === 0, `gym 2 saw gyms [${asSouth}], a request without a gym saw [${asNobody}]`);
const wrote = await app.begin(async (tx) => { await tx`select set_config('app.gym', '2', true)`; return tx`insert into credit values (1, 99, 1000)`; }).then(() => true, () => false);
const north = await newClass(1);
const crossed = await app.begin(async (tx) => { await tx`select set_config('app.gym', '2', true)`; return tx`select book(${north}, 1)`; }).then(() => true, () => false);
note("gyms", "A request for one gym cannot book in another", !crossed && (await booked(north)) === 0, crossed ? "it could" : "the class was not found");
note("gyms", "A gym cannot write to another", !wrote, wrote ? "it could" : "the database refused");

// 5. Several workers send reminders. One stops in the middle.
await db`insert into reminder (booking_id) select generate_series(1, 500)`;
const sent = new Map<number, number>();
const take = (crashes: boolean) => db.begin(async (tx) => {
  const [job] = await tx`select id from reminder where sent_at is null order by id limit 1 for update skip locked`;
  if (!job) return false;
  if (crashes) throw new Error("stopped before sending");
  sent.set(Number(job.id), (sent.get(Number(job.id)) ?? 0) + 1);
  await tx`update reminder set sent_at = now() where id = ${job.id}`;
  return true;
});
await all(20, () => take(true).catch(() => {}));
await all(8, async () => { while (await take(false)); });
const doubles = [...sent.values()].filter((times) => times > 1).length;
note("jobs", "Every reminder is sent, and none twice", sent.size === 500 && doubles === 0, `8 workers, 20 stopped before sending: ${sent.size} of 500 sent, ${doubles} twice`);

// The worst moment to stop: the message is out, and the database does not know it yet.
await db`insert into reminder (booking_id) values (501)`;
let messages = 0;
const sendAndStop = (stops: boolean) => db.begin(async (tx) => {
  const [job] = await tx`select id from reminder where sent_at is null limit 1 for update skip locked`;
  if (!job) return;
  messages += 1;
  if (stops) throw new Error("stopped after sending");
  await tx`update reminder set sent_at = now() where id = ${job.id}`;
});
await sendAndStop(true).catch(() => {});
await sendAndStop(false);
note("jobs", "A worker that stops right after sending does not send again", messages === 1, `the member got ${messages} messages`, "gap");

await Bun.write(`${import.meta.dir}/results.json`, `${JSON.stringify(results, null, 2)}\n`);
for (const { decision, claim, held, seen, expected } of results) console.log(`${held ? "holds " : expected ? "breaks, as expected" : "BREAKS"}  ${decision}: ${claim} (${seen})`);
await Promise.all([db.close(), app.close()]);
process.exit(results.some(({ held, expected }) => held === (expected !== undefined)) ? 1 : 0);
