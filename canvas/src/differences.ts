export type Pixels = { width: number; height: number; /** Four bytes for each pixel, as a canvas gives them. */ data: ArrayLike<number> };
export type Box = { x: number; y: number; width: number; height: number };

/** A JPEG is never exact. Less than this cannot be seen. */
const TOLERANCE = 24;
const CELL = 8;
/** Cells this near to each other belong to the same change. */
const GAP = 3;
const MOST = 12;

const differs = (a: Pixels, b: Pixels, i: number, j: number) =>
  Math.abs((a.data[i] ?? 0) - (b.data[j] ?? 0)) > TOLERANCE || Math.abs((a.data[i + 1] ?? 0) - (b.data[j + 1] ?? 0)) > TOLERANCE || Math.abs((a.data[i + 2] ?? 0) - (b.data[j + 2] ?? 0)) > TOLERANCE;

function isSameRow(a: Pixels, b: Pixels, y: number, z: number) {
  for (let x = 0; x < a.width; x += 1) if (differs(a, b, (y * a.width + x) * 4, (z * b.width + x) * 4)) return false;
  return true;
}

/** Joins cells that are near to each other. */
function join(cells: Set<number>, columns: number, shift: number, picture: Pixels): Box[] {
  const boxes: Box[] = [];
  const left = new Set(cells);
  for (const first of cells) {
    if (!left.delete(first)) continue;
    let [x1, y1, x2, y2] = [Infinity, Infinity, 0, 0];
    const queue = [first];
    for (let cell = queue.pop(); cell !== undefined; cell = queue.pop()) {
      const [x, y] = [cell % columns, Math.floor(cell / columns)];
      [x1, y1, x2, y2] = [Math.min(x1, x), Math.min(y1, y), Math.max(x2, x), Math.max(y2, y)];
      for (let dy = -GAP; dy <= GAP; dy += 1) for (let dx = -GAP; dx <= GAP; dx += 1) {
        const near = (y + dy) * columns + x + dx;
        if (x + dx >= 0 && x + dx < columns && left.delete(near)) queue.push(near);
      }
    }
    const [x, y] = [x1 * CELL, y1 * CELL + shift];
    boxes.push({ x, y, width: Math.min(picture.width, (x2 + 1) * CELL) - x, height: Math.min(picture.height, (y2 + 1) * CELL + shift) - y });
  }
  return boxes.sort((a, b) => b.width * b.height - a.width * a.height).slice(0, MOST);
}

/** The part of a box in which something is drawn. */
function trim(picture: Pixels, box: Box): Box {
  const at = (x: number, y: number) => (y * picture.width + x) * 4;
  const corners = [at(box.x, box.y), at(box.x + box.width - 1, box.y), at(box.x, box.y + box.height - 1), at(box.x + box.width - 1, box.y + box.height - 1)];
  // What is drawn can touch a corner. The color that most of them have is behind it.
  const alike = (corner: number) => corners.filter((other) => !differs(picture, picture, corner, other)).length;
  const corner = corners.reduce((best, next) => (alike(next) > alike(best) ? next : best));
  const isPlain = (x: number, y: number) => !differs(picture, picture, corner, (y * picture.width + x) * 4);
  const isPlainRow = (y: number, from: number, to: number) => { for (let x = from; x < to; x += 1) if (!isPlain(x, y)) return false; return true; };
  const isPlainColumn = (x: number, from: number, to: number) => { for (let y = from; y < to; y += 1) if (!isPlain(x, y)) return false; return true; };
  let [left, top, right, bottom] = [box.x, box.y, box.x + box.width, box.y + box.height];
  while (top < bottom && isPlainRow(top, left, right)) top += 1;
  while (top < bottom && isPlainRow(bottom - 1, left, right)) bottom -= 1;
  while (left < right && isPlainColumn(left, top, bottom)) left += 1;
  while (left < right && isPlainColumn(right - 1, top, bottom)) right -= 1;
  return { x: left, y: top, width: right - left, height: bottom - top };
}

const isEmpty = ({ width, height }: Box) => width === 0 || height === 0;

/** Whether both boxes show the same. A few pixels at the edges of letters can differ after a move. */
function showsTheSame(one: Pixels, a: Box, other: Pixels, b: Box) {
  if (Math.abs(a.width - b.width) > 2 || Math.abs(a.height - b.height) > 2) return false;
  const [width, height] = [Math.min(a.width, b.width), Math.min(a.height, b.height)];
  let count = 0;
  for (let y = 0; y < height; y += 1) for (let x = 0; x < width; x += 1) {
    if (differs(one, other, ((a.y + y) * one.width + a.x + x) * 4, ((b.y + y) * other.width + b.x + x) * 4)) count += 1;
  }
  return count < 0.01 * width * height;
}

/** Where two pictures of a page differ. What only moved because something else grew does not count. */
export function differences(before: Pixels, after: Pixels): { before: Box[]; after: Box[] } {
  if (before.width !== after.width) return { before: [], after: [{ x: 0, y: 0, width: after.width, height: after.height }] };
  const least = Math.min(before.height, after.height);
  let top = 0;
  while (top < least && isSameRow(before, after, top, top)) top += 1;
  let bottom = 0;
  while (bottom < least - top && isSameRow(before, after, before.height - 1 - bottom, after.height - 1 - bottom)) bottom += 1;
  const columns = Math.ceil(after.width / CELL);
  /** The cells of the changed part of `one` that are not the same in `other`. What is only empty there stays out. */
  const mark = (one: Pixels, other: Pixels) => {
    const cells = new Set<number>();
    for (let y = top; y < one.height - bottom; y += 1) {
      const isPaired = y < other.height - bottom;
      for (let x = 0; x < one.width; x += 1) {
        const i = (y * one.width + x) * 4;
        // Rows that the other one does not have only count where something is drawn.
        if (isPaired ? differs(one, other, i, i) : x > 0 && differs(one, one, i, i - 4)) cells.add(Math.floor((y - top) / CELL) * columns + Math.floor(x / CELL));
      }
    }
    return join(cells, columns, top, one);
  };
  /** Nothing is drawn where the other one has something. A plain area with another color stays as it is. */
  const tight = (one: Pixels, other: Pixels) => mark(one, other).map((box) => {
    const part = trim(one, box);
    return isEmpty(part) && isEmpty(trim(other, box)) ? box : part;
  });
  const [old, now] = [tight(before, after), tight(after, before)];
  const isMoved = (box: Box, one: Pixels, others: Box[], other: Pixels) => others.some((place) => !isEmpty(place) && showsTheSame(one, box, other, place));
  return {
    before: old.filter((box) => !isEmpty(box) && !isMoved(box, before, now, after)),
    after: now.filter((box) => !isEmpty(box) && !isMoved(box, after, old, before)),
  };
}
