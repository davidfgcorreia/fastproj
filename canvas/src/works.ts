import type { SetupFacts } from "./api";

export type Works = { title: string; note: string; isGood: boolean; /** What Claude is asked for when the user wants it. */ ask?: string };

const list = (names: string[]) => (names.length < 2 ? names.join("") : `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`);
const ADD_WAY_IN = "The app starts, but its pages ask to sign in and the file has no [[sign_in]] steps. Add them, with a user that exists in the first data. Change nothing else.";
const WAYS_IN: Record<SetupFacts["way_in"], Works> = {
  file: { title: "It can sign in", note: "The file says how. So it also sees the pages behind the sign-in.", isGood: true },
  demo: { title: "It can sign in", note: "It does what the latest demo did, as the file has no steps for it.", isGood: true },
  unknown: { title: "It does not know how to sign in", note: "That is fine when your app has no sign-in. Otherwise it only sees the page where people sign in.", isGood: false, ask: ADD_WAY_IN },
};

/** What fastproj can do with the app, from the saved file and from what it has done with it. `pictures` were taken of the last commit, and `opened` is where the first page led when the user just tried the saved file. */
export function worksIn({ services, containers, browser_tests, way_in, is_committed }: SetupFacts, pictures: number, opened?: string): Works[] {
  const parts = `${list(services)}${containers.length > 0 ? `, with ${list(containers)}` : ""}`;
  return [
    pictures > 0
      ? { title: "Your app starts", note: `${parts}. It took ${pictures} picture${pictures === 1 ? "" : "s"} of your last commit.`, isGood: true }
      : opened !== undefined ? { title: "Your app starts", note: `${parts}. You just tried it.`, isGood: true }
      : { title: "It knows how your app starts", note: `${parts}. It has no pictures of your last commit yet, so this is not proven.`, isGood: false },
    way_in === "unknown" && opened !== undefined && /log-?in|sign-?in|auth/i.test(opened)
      ? { ...WAYS_IN.unknown, note: `Your app leads to ${opened} first, so fastproj cannot see the pages behind it.` }
      : WAYS_IN[way_in],
    browser_tests.length > 0
      ? { title: "Your browser tests run on every change", note: list(browser_tests), isGood: true }
      : { title: "No browser tests are named", note: "The demo of each task is still played. Name the tests in the file if you have some.", isGood: false },
    ...(is_committed ? [] : [{ title: "The file is not in your last commit", note: "Agents begin with your last commit, so they do not have it. Commit it yourself.", isGood: false }]),
  ];
}
