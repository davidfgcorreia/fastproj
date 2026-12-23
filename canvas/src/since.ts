import type { News, Review } from "./api";
import { linkId } from "./selection";

/** A review in which only what is new counts as changed. */
export function onlyNew(review: Review, news: News): Review {
  const links = new Map(news.links.map((link) => [linkId(link), link.change]));
  const again = <T extends { change: string }>(items: T[], changeOf: (item: T) => T["change"] | undefined) => items.flatMap((item) => {
    const change = changeOf(item);
    // What was already gone at the last look is not there any more.
    return change ? [{ ...item, change }] : item.change === "removed" ? [] : [{ ...item, change: "same" }];
  });
  return {
    nodes: again(review.nodes, ({ id }) => news.nodes[id]),
    links: again(review.links, (link) => links.get(linkId(link))),
    files: news.files,
    reached: [],
  };
}
