# Design

The interface explains itself. White surfaces, one ink, and one bright blue for what moves the work on. Every other colour is kept for what it means, so a colour on the screen always tells something. People who know Linear, Stripe or Vercel should feel at home.

The styles are in `canvas/src/styles`. Every colour, radius, shadow and font is in `tokens.css`, for the light and the dark theme. Other files only use those names.

## Colour

Each hue has one meaning.

| Meaning | Hue |
|---|---|
| Page, component, endpoint, table | Blue, teal, violet, magenta |
| Added, changed or needs you, removed or failed | Green, amber, red |
| Focus, being worked on, connected to what is selected | Bright blue |
| The next step, the page that is open, the step you are at | Strong blue, `--action`, with white text |
| How much care a folder needs | From green over amber to red |

- Never use a colour of the first two rows as decoration.
- Colour always comes with a word or an icon.
- Text has a contrast of at least 4.5 to 1 in both themes.
- Amber text uses `--changed`. A solid amber badge uses `--changed-badge` with dark ink on it.

## Type

Mona Sans for everything, JetBrains Mono for code and paths. Both are part of the program, because it works without the internet. Text is 14px, side notes 12.5px, panel titles 18px, page titles 28px, and the question on *Home* 32px.

Names on the map keep about the same size on the screen at every zoom, as far as their box has room.

## The map

- The whole map fits the window when it opens. A map with many rows gets wider boxes.
- A box has a light tint of the colour of its kind. From far away it shows real screens of the pages and components in it, or lists what is in it: first what changed, then what has the most connections. A low box puts all of that on one line.
- Arrows along a row always show, because they tell how the app works. All other lines only show for the box that is pointed at or selected.
- Esc and *Whole project* lead back out.
- In a review, a box where nothing happened has no fill and grey text. A box where something happened gets a stronger fill, an outline in its own colour, and its icons.
- Going into a box always ends at a size at which its blocks can be read.
- Coming back to a map shows it as it was left.
- Designing happens on dotted paper. What exists has no colour there, so that only the drawing stands out.
- A dashed line means planned. A solid line means it exists.
- A small square in the colour of a kind stands in front of its name. It is the key of the map.

## What teaches

Someone who opens a page for the first time has to know what it is for without asking.

- Every page without a map starts with an `Intro`: what you get from it, a picture of its own, and three steps with what they cost. The user can make it small, and it stays small.
- A `Scene` is a small drawing made of the blocks of the map, in their colours. Each page has its own, so pages can be told apart at a glance. Scenes are only decoration for what the words already say.
- *First steps* on *Home* are ticked off by what the user does, not by reading.
- `Verdict` says what to think of a task: a few words, the worst reason in plain words, and what to do next. It is the same on *Home*, in the bar on top and in the review, and it decides which button is filled. Never show the name of a command where a verdict fits.
- A verdict is only green for what was looked at. What nobody has seen or tested is said in the verdict, not further down.
- The map of a design is the user's drawing. Nothing on it moves unless they or Claude change it, and what Claude changed is marked with `data-fresh`.
- A button that costs money says how much, or stands next to a line that does.
- Name things by what the user wants (*Compare ways*), not by how they are built.

## Components

- `.offer` is a button with an icon and a line that says what happens. Use it for features that are easily missed.

- `.action` is a button. `.action.plain` has no outline, for bars. `.action.primary` is the next step, once in each group of buttons. `.action.danger` deletes.
- `Menu` is for options that are rarely needed. A bar only has what is used all the time.
- Ctrl+K finds every page, block, file and task. New pages belong in its list.
- `.switch` chooses between two views of the same thing.
- `.marks` are the icons with a number on the map.
- Parts of a panel are separated by a line, not put in cards.
- Things that float over the page have `--float`. Things that can be pressed have `--lift`. Nothing else has a shadow.
- Movement only shows a change of state, and takes 150ms.
