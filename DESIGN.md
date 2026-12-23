# Design

The interface is quiet: white surfaces, thin lines and one ink. Colour is kept for what it means, so a colour on the screen always tells something. People who know Linear, Stripe or Vercel should feel at home.

The styles are in `canvas/src/styles`. Every colour, radius, shadow and font is in `tokens.css`, for the light and the dark theme. Other files only use those names.

## Colour

Each hue has one meaning.

| Meaning | Hue |
|---|---|
| Page, component, endpoint, table | Blue, teal, violet, magenta |
| Added, changed or needs you, removed or failed | Green, amber, red |
| Focus, being worked on, connected to what is selected | Bright blue |
| Buttons for the next step | Ink |

- Never use a colour of the first two rows as decoration.
- Colour always comes with a word or an icon.
- Text has a contrast of at least 4.5 to 1 in both themes.
- Amber text uses `--changed`. A solid amber badge uses `--changed-badge` with dark ink on it.

## Type

Mona Sans for everything, JetBrains Mono for code and paths. Both are part of the program, because it works without the internet. Text is 14px, side notes 12.5px, panel titles 18px, page titles 26px, and the question on *Home* 30px.

Names on the map keep about the same size on the screen at every zoom, as far as their box has room.

## The map

- The whole map fits the window when it opens. A map with many rows gets wider boxes.
- A box has a light tint of the colour of its kind. From far away it lists what is in it: first what changed, then what has the most connections. A low box puts all of that on one line.
- Lines between boxes only show for the box that is pointed at or selected.
- In a review, a box where nothing happened has no fill and grey text. A box where something happened gets a stronger fill, an outline in its own colour, and its icons.
- Going into a box always ends at a size at which its blocks can be read.
- Coming back to a map shows it as it was left.
- A dashed line means planned. A solid line means it exists.
- A small square in the colour of a kind stands in front of its name. It is the key of the map.

## Components

- `.action` is a button. `.action.plain` has no outline, for bars. `.action.primary` is the next step, once in each group of buttons. `.action.danger` deletes.
- `Menu` is for options that are rarely needed. A bar only has what is used all the time.
- Ctrl+K finds every page, block, file and task. New pages belong in its list.
- `.switch` chooses between two views of the same thing.
- `.state` says how a run is doing.
- `.marks` are the icons with a number on the map.
- Parts of a panel are separated by a line, not put in cards.
- Things that float over the page have `--float`. Things that can be pressed have `--lift`. Nothing else has a shadow.
- Movement only shows a change of state, and takes 150ms.
