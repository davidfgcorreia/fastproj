# Design

The interface looks like a land-use plan: paper, ink, and one solid colour for each kind of area. What matters is inked. The rest stays paper.

The styles are in `canvas/src/styles`. Every colour, radius, shadow and font is in `tokens.css`, for the light and the dark theme. Other files only use those names.

## Colour

Each hue has one meaning.

| Meaning | Hue |
|---|---|
| Page, component, endpoint, table | Blue, teal, violet, magenta |
| Added, changed or needs you, removed or failed | Green, amber, red |
| Focus, being worked on, connected to what is selected | Bright blue |
| Buttons for the next step, and what is selected | Ink |

- Never use a colour of the first two rows as decoration.
- Colour always comes with a word or an icon.
- Text has a contrast of at least 4.5 to 1 in both themes.
- Amber text uses `--changed`. A solid amber badge uses `--changed-badge` with dark ink on it.

## Type

Mona Sans for everything, JetBrains Mono for code and paths. Both are part of the program, because it works without the internet. Text is 14px, side notes 12.5px, panel titles 20px and page titles 26px.

Names on the map keep about the same size on the screen at every zoom, as far as their box has room.

## The map

- A row is a sheet of paper. A box on it is filled with the colour of its kind.
- In a review, a box where nothing happened is blank paper with a thin line. A box where something happened gets a stronger fill, an outline in its own colour, and its icons.
- A dashed line means planned. A solid line means it exists.
- A small square in the colour of a kind stands in front of its name. It is the key of the map.

## Components

- `.action` is a button. `.action.primary` is the next step, once in each group of buttons. `.action.danger` deletes.
- `.switch` chooses between two views of the same thing.
- `.state` says how a run is doing.
- `.marks` are the icons with a number on the map.
- Parts of a panel are separated by a line, not put in cards.
- Things that float over the page have `--float`. Things that can be pressed have `--lift`. Nothing else has a shadow.
- Movement only shows a change of state, and takes 140ms.
