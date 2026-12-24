// Writes gym.html from the stories, the library and what the checks saw. The state of a card is never written by hand.
import app from "./app.json"; import systems from "../../library/systems.json"; import results from "./results.json"; import rush from "./rush.json";

const safe = (text: unknown) => String(text).replace(/[&<>"]/g, (sign) => `&#${sign.charCodeAt(0)};`);
type Decision = (typeof app.decisions)[number];
const slowest = Math.max(...rush.waits_ms);
const checksOf = ({ id, ...card }: Decision) => [
  ...results.filter(({ decision }) => decision === id).map(({ claim, held, seen, expected }) => ({ claim, held, seen, isKnown: expected !== undefined, isGap: expected === "gap" })),
  ...("rush_below_ms" in card ? [{ claim: `200 people get an answer in under ${card.rush_below_ms! / 1000} seconds`, held: slowest < card.rush_below_ms!, seen: `the last one waited ${slowest} ms in the running app, with ${rush.app_cpus} of a processor for the app and ${rush.cpus} for the database`, isKnown: false, isGap: false }] : []),
];
const STATES = { tested: ["✓", "Tested by running it"], gap: ["!", "Tested, and it has a gap"], paper: ["○", "Only on paper"], broken: ["✕", "Does not hold"] } as const;
const stateOf = (card: Decision): keyof typeof STATES => { const all = checksOf(card), checks = all.filter(({ isKnown }) => !isKnown); return checks.length === 0 ? "paper" : !checks.every(({ held }) => held) ? "broken" : all.some(({ isGap }) => isGap) ? "gap" : "tested"; };
const states = app.decisions.map(stateOf);
const story = (id: string) => app.stories.find((it) => it.id === id)!;
const system = (id: string) => { const found = systems.find((it) => it.id === id); if (!found) throw new Error(`no system ${id}`); return found; };
for (const card of app.decisions) { card.stories.forEach(story); card.seen_in.forEach(system); }

const cardOf = (card: Decision) => {
  const state = stateOf(card), checks = checksOf(card);
  const row = (name: string, text: string) => `<dt>${name}</dt><dd>${text}</dd>`;
  return `<article id="${card.id}" class="${state}"><p class="state">${STATES[state].join(" ")}</p><h3>${safe(card.title)}</h3><p>${safe(card.why)}</p>
  ${checks.length ? `<ul class="checks">${checks.map(({ claim, held, seen, isKnown, isGap }) => `<li class="${held ? "ok" : isKnown ? "known" : "no"}"><b>${held ? "✓" : isKnown ? "!" : "✕"} ${safe(claim)}</b><span>${held ? "Holds" : isGap ? "A gap to close" : isKnown ? "Breaks, so we did not choose it" : "Breaks"}: ${safe(seen)}</span></li>`).join("")}</ul>` : ""}
  <dl>${row("Instead of", safe(card.instead))}${row("Against it", safe(card.against))}${row("Wrong if", safe(card.wrong_if))}
  ${card.seen_in.length === 0 ? "" : row("Learned from", [...card.seen_in.map((id) => `<a href="#system-${id}">${safe(system(id).name)}</a>`), ...("docs" in card ? card.docs! : []).map(({ name, url }) => `<a href="${safe(url)}">${safe(name)}</a>`)].join(", "))}</dl></article>`;
};
await Bun.write(`${import.meta.dir}/gym.html`, `<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>${safe(app.name)}: decisions</title><style>
:root{color-scheme:light dark;--ink:light-dark(#171a21,#eceef2);--muted:light-dark(#5a6170,#a3aab8);--line:light-dark(#dfe2e8,#343841);--paper:light-dark(#fff,#15171c);--soft:light-dark(#f6f7f9,#1d2027);--ok:light-dark(#137333,#7ddc96);--warn:light-dark(#8a5300,#f3b95f);--no:light-dark(#b3261e,#ff9d94);--link:light-dark(#1f4fd8,#9db8ff)}
*{box-sizing:border-box}body{margin:0;background:var(--paper);color:var(--ink);font:16px/1.5 "Mona Sans",system-ui,sans-serif}main{max-width:1080px;margin:auto;padding:48px 24px 80px}a{color:var(--link)}
h1{margin:0;font-size:32px;line-height:1.2}h2{margin:56px 0 8px;font-size:22px}h3{margin:4px 0 8px;font-size:19px;line-height:1.3}p{margin:0 0 12px}.quiet,dt,.state,.checks span{color:var(--muted)}
.sum{display:flex;flex-wrap:wrap;gap:8px 28px;margin:20px 0 0;padding:0;list-style:none}.two{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,320px),1fr));gap:0 48px}
.stories{padding:0;list-style:none}.stories li{padding:10px 0;border-top:1px solid var(--line)}.stories a{display:inline-block;margin-right:12px;font-size:14px}
article{margin:16px 0;padding:22px 24px;border:1px solid var(--line);border-radius:12px;scroll-margin:16px}.state{margin:0;font-size:14px;font-weight:600}.tested .state,.ok b{color:var(--ok)}.known b,.gap .state{color:var(--warn)}.broken .state,.no b{color:var(--no)}
.checks{margin:0 0 16px;padding:4px 16px;border-radius:8px;background:var(--soft);list-style:none}.checks li{padding:8px 0}.checks span{display:block;font-size:14px}
dl{display:grid;grid-template-columns:110px 1fr;gap:6px 16px;margin:0}dd{margin:0}@media(max-width:560px){dl{grid-template-columns:1fr}dd{margin-bottom:8px}}
.system{padding:18px 0;border-top:1px solid var(--line);scroll-margin:16px}q{color:var(--muted)}
</style><main><h1>${safe(app.name)}</h1><p>${safe(app.idea)}</p>
<ul class="sum">${(Object.keys(STATES) as (keyof typeof STATES)[]).map((state) => [state, states.filter((it) => it === state).length] as const).filter(([, count]) => count).map(([state, count]) => `<li class="${state}"><span class="state">${STATES[state][0]} ${count} ${state === "tested" ? "tested by running" : state === "gap" ? "tested, with a gap" : state === "paper" ? "only on paper" : "do not hold"}</span></li>`).join("")}</ul>
<h2>What it should do</h2><p class="quiet">${safe(app.guesses)}</p><div class="two"><ul class="stories">${app.stories.map(({ id, text }) => `<li>${safe(text)}<br>${app.decisions.filter(({ stories, id: own }) => stories.includes(id) && own !== "one-app").map(({ id, title }) => `<a href="#${id}">${safe(title)}</a>`).join("")}</li>`).join("")}</ul>
<div><h3>Limits</h3><ul>${app.limits.map((it) => `<li>${safe(it)}</li>`).join("")}</ul><h3>Decided by you</h3><ul>${app.answers.map(({ ask, answer }) => `<li>${safe(ask)} <b>${safe(answer)}</b></li>`).join("")}</ul><h3>Still to decide</h3><ul>${app.questions.map(({ ask, changes }) => `<li>${safe(ask)} <span class="quiet">Changes ${safe(changes)}.</span></li>`).join("")}</ul></div></div>
<h2>Decisions</h2><p class="quiet">Each one says why, what speaks against it and when to change it. Only a check that ran can make it “tested”.</p>${app.decisions.map(cardOf).join("")}
<h2>Systems to learn from</h2><p class="quiet">Their size is there to compare with yours. A good choice for them can be wrong for you.</p>
${systems.map((it) => `<div class="system" id="system-${it.id}"><h3>${safe(it.name)}${it.year ? `, ${it.year}` : ""}</h3><p>${safe(it.lesson)}.</p><dl><dt>Size</dt><dd>${safe(it.size)}</dd><dt>Problem</dt><dd>${safe(it.problem)}</dd><dt>Choice</dt><dd>${safe(it.chose)}</dd><dt>Wrong if</dt><dd>${safe(it.not_when)}</dd><dt>They say</dt><dd><q>${safe(it.quote)}</q> <a href="${safe(it.url)}">${"is_secondhand" in it ? "Read the report by InfoQ" : "Read it"}</a></dd></dl></div>`).join("")}
</main></html>`);
console.log(app.decisions.map(({ id }, index) => `${id}: ${states[index]}`).join("\n"));
