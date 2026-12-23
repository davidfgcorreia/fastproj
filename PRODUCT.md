# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Users

One developer, on their own Linux machine, with a large screen. They design features for their own projects, hand them to agents, and judge what came back. They are often away while agents work, and come back to see where they are needed.

## Product Purpose

See a codebase as a map, design a feature on it, let a team of Claude Code agents build it, and review the result on the same map with the changed pages running in place. It succeeds when the developer can tell, without reading every line, what changed, what it affects, and whether it works.

## Positioning

The map you design on, the map the agents fill in and the map you review on are the same one. Changed screens are shown live and as before and after pictures, inside their place in the code.

## Operating Context

- Pages: Home, Architecture (view and design), Files with what needs care, Review, Speed, Safety net (what is checked, rules, proofs), Setup. A page answers one question of the developer, and answers it before anything is asked. Tasks are in a bar on top, with what needs the developer first.
- Architecture is a matrix: a row for each thing the app is about, and columns for pages, components, API and data. It is zoomed from names down to code.
- A review shows the whole project with icons where something changed. The right bar has the demo, how to check it, problems, checks, benchmarks and the decision buttons.
- Sessions are long, at any time of day, in light or dark as the system says.

## Capabilities and Constraints

- A Rust program that serves an embedded React app. It works without an internet connection, so fonts and icons are part of it.
- Analyses TypeScript, Python and Rust.
- Pictures of the user's own app appear all over the interface, in any colours.
- Colours carry meaning: four kinds of block, and added, changed, removed, problem, reached.

## Evidence on Hand

The open source FastAPI template and dub are used as test projects. There are no customers, quotes or public numbers.

## Product Principles

1. What needs the developer comes first.
2. Show the thing itself, not a description of it.
3. The whole stays in view while a part is looked at.
4. Nothing is said to work unless it was run.

## Accessibility & Inclusion

Colour is never the only sign of a state. Everything works with a keyboard. Names on the map stay readable at every zoom level.
