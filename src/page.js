// What the demo runs inside a page. Every function sees the page like a person: only what is visible and reachable counts.
(() => {
  // Text the demo wrote itself proves nothing.
  const written = new WeakSet();
  let target;

  const clean = (text) => (text ?? "").replace(/\s+/g, " ").trim().toLowerCase();
  const all = (root = document) => [...root.querySelectorAll("*")].flatMap((e) => (e.shadowRoot ? [e, ...all(e.shadowRoot)] : [e]));
  const parent = (e) => e.assignedSlot ?? e.parentElement ?? e.getRootNode().host ?? null;
  const isWithin = (e, outer) => { for (; e; e = parent(e)) if (e === outer) return true; return false; };
  const describe = (e) => `<${e.tagName.toLowerCase()}> "${clean(e.getAttribute("aria-label") || e.innerText).slice(0, 60)}"`;

  /** The elements at a point, the top one first, also inside web components. */
  const stackAt = (x, y, root = document) => root.elementsFromPoint(x, y).flatMap((e) => (e.shadowRoot && e.shadowRoot !== root ? [...stackAt(x, y, e.shadowRoot), e] : [e]));

  const isDrawn = (e) => {
    const { width, height } = e.getBoundingClientRect();
    return width > 0 && height > 0 && e.checkVisibility({ opacityProperty: true, visibilityProperty: true });
  };
  const middle = (box) => ({ x: box.x + box.width / 2, y: box.y + box.height / 2 });
  const show = (e) => e.scrollIntoView({ block: "center", inline: "center", behavior: "instant" });

  const isOpaque = (e) => {
    const style = getComputedStyle(e);
    if (style.backgroundImage.includes("url(") || ["IMG", "VIDEO", "CANVAS", "IFRAME"].includes(e.tagName)) return true;
    const color = style.backgroundColor;
    const alpha = color === "transparent" ? 0 : Number(/\/\s*([\d.]+)/.exec(color)?.[1] ?? /^rgba\(.*,\s*([\d.]+)\)$/.exec(color)?.[1] ?? 1);
    return alpha * Number(style.opacity) > 0.9;
  };

  /** Where the text of an element is drawn. The element itself can be much larger. */
  const textBox = (e, wanted) => {
    const node = [...e.childNodes].find((node) => node.nodeType === Node.TEXT_NODE && clean(node.data).includes(wanted));
    if (!node) return e.getBoundingClientRect();
    const range = document.createRange();
    range.selectNodeContents(node);
    return range.getBoundingClientRect();
  };

  const isReadable = (e, wanted) => {
    if (!isDrawn(e)) return false;
    show(e);
    const { x, y } = middle(textBox(e, wanted));
    if (x < 0 || y < 0 || x > innerWidth || y > innerHeight) return false;
    if (getComputedStyle(e).pointerEvents === "none") return true;
    const stack = stackAt(x, y);
    const index = stack.findIndex((other) => isWithin(other, e));
    return index >= 0 && !stack.slice(0, index).some((cover) => !isWithin(e, cover) && isOpaque(cover));
  };

  const shownText = (e) => {
    if (["SCRIPT", "STYLE", "TEMPLATE", "NOSCRIPT", "OPTION", "OPTGROUP", "HEAD", "TITLE"].includes(e.tagName)) return "";
    if (e.tagName === "SELECT") return e.selectedOptions[0]?.text;
    if (["INPUT", "TEXTAREA"].includes(e.tagName)) return e.type === "password" ? "" : e.value;
    return e.innerText;
  };

  /** Whether the text is on the page. Of nested elements that contain it, only the innermost ones are looked at. */
  function see(wanted) {
    const text = clean(wanted);
    const fitting = all().filter((e) => e !== document.documentElement && clean(shownText(e)).includes(text));
    const innermost = fitting.filter((e) => !fitting.some((other) => other !== e && isWithin(other, e)));
    // The text of a list holds all its options, also those that are not chosen.
    const isOnlyAnOption = (e) => !["SELECT"].includes(e.tagName) && [...e.querySelectorAll("select")].some((list) => clean(list.innerText).includes(text))
      && ![...e.childNodes].some((node) => node.nodeType === Node.TEXT_NODE && clean(node.data).includes(text));
    const isWritten = (e) => { for (; e; e = parent(e)) if (written.has(e)) return true; return false; };
    const honest = innermost.filter((e) => !isWritten(e) && !isOnlyAnOption(e));
    if (honest.some((e) => isReadable(e, text))) return { x: 0, y: 0 };
    if (honest.length > 0) return { problem: `The text is in ${describe(honest[0])}, but it is hidden, covered or outside the page.` };
    return innermost.length > 0 ? { problem: "The text is only in a field that the demo filled in, or in a list that is not set to it." } : null;
  }

  const ROLES = "button,link,tab,menuitem,menuitemcheckbox,menuitemradio,option,checkbox,radio,switch,treeitem,combobox".split(",");
  const CLICKABLE = ["button", "a[href]", "a[role]", "summary", "label", "input", "select", "[onclick]", "[data-testid]", ...ROLES.map((role) => `[role=${role}]`)].join(",");
  const isClickable = (e) => e.matches(CLICKABLE) || (getComputedStyle(e).cursor === "pointer" && e.innerText);
  const named = (e, id) => { const ids = e.getAttribute(id)?.split(/\s+/) ?? []; return ids.map((id) => e.getRootNode().getElementById?.(id)?.innerText).join(" "); };
  const clickNames = (e) => [e.getAttribute("aria-label"), named(e, "aria-labelledby"), e.innerText, e.title, e.dataset.testid, ["submit", "button", "reset"].includes(e.type) ? e.value : ""];
  const fieldNames = (e) => [...[...(e.labels ?? [])].map((label) => label.innerText), e.getAttribute("aria-label"), named(e, "aria-labelledby"), e.placeholder, e.name, e.id, e.dataset.testid];
  const isField = (e) => e.matches("input, textarea, select, [contenteditable]:not([contenteditable=false])");

  /** Finds a button, link or field by its name. `isLoose` also takes names that only contain the wanted words. */
  function reach(purpose, wanted, isLoose) {
    const name = clean(wanted);
    const [isRight, names] = purpose === "fill" ? [isField, fieldNames] : [isClickable, clickNames];
    const candidates = all().filter((e) => isRight(e) && isDrawn(e));
    // A label often ends in a star or a colon.
    const bare = (text) => clean(text).replace(/\s*[*:]+$/, "");
    const has = (e, test) => names(e).some((name) => name && test(bare(name)));
    let found = candidates.filter((e) => has(e, (other) => other === bare(wanted)));
    if (found.length === 0 && isLoose) {
      const words = new RegExp(`(^|[^\\p{L}\\p{N}])${name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}($|[^\\p{L}\\p{N}])`, "u");
      found = candidates.filter((e) => has(e, (other) => words.test(other)));
      // A card that holds the button also contains its words.
      found = found.filter((e) => !found.some((other) => other !== e && isWithin(other, e)));
    }
    let problem = null;
    for (const e of found) {
      if (e.matches(":disabled, [aria-disabled=true]")) { problem = `${describe(e)} is disabled.`; continue; }
      if (purpose === "fill" && e.readOnly) { problem = `${describe(e)} is read-only.`; continue; }
      show(e);
      const { x, y } = middle(e.getBoundingClientRect());
      const top = stackAt(x, y)[0];
      const isHit = top && (isWithin(top, e) || [...(e.labels ?? [])].some((label) => isWithin(top, label)));
      if (!isHit) { problem = `${describe(e)} is there, but ${top ? describe(top) : "nothing"} is in front of it.`; continue; }
      target = e;
      // The demo has one tab. A link that opens another one is followed in this one.
      for (let link = e; link; link = parent(link)) if (link.tagName === "A") link.removeAttribute("target");
      return { x, y };
    }
    return problem && { problem };
  }

  /** Gets the field ready for typing. Returns true when the value is already in, and a problem when it cannot be. */
  function startFilling(value) {
    const field = target;
    written.add(field);
    field.focus();
    const set = (value) => {
      Object.getOwnPropertyDescriptor(Object.getPrototypeOf(field), "value").set.call(field, value);
      field.dispatchEvent(new Event("input", { bubbles: true }));
      field.dispatchEvent(new Event("change", { bubbles: true }));
    };
    if (field.tagName === "SELECT") {
      const option = [...field.options].find((option) => !option.disabled && (clean(option.text) === clean(value) || option.value === value));
      if (!option) return { problem: `The list has no option "${value}". It has: ${[...field.options].map((option) => option.text).join(" | ")}` };
      set(option.value);
      return true;
    }
    if (["checkbox", "radio", "file", "submit", "button"].includes(field.type)) return { problem: `A ${field.type} cannot be filled in. Click it instead.` };
    if (["date", "time", "datetime-local", "month", "week", "color", "range"].includes(field.type)) {
      set(value);
      return true;
    }
    if (field.select) field.select();
    else getSelection().selectAllChildren(field);
    return false;
  }

  /** Whether the field now holds the value. It may have been formatted, so only letters and digits count. */
  function isFilled(value) {
    const plain = (text) => (text ?? "").replace(/[^\p{L}\p{N}]/gu, "");
    const field = target.tagName === "SELECT" ? `${target.value}${target.selectedOptions[0]?.text}` : target.value ?? target.innerText;
    return plain(field).includes(plain(value));
  }

  function summary() {
    const shown = (test, name) => all().filter((e) => test(e) && isDrawn(e)).map(name).map((name) => clean(name).slice(0, 60)).filter(Boolean).slice(0, 40).join(" | ");
    const first = (names) => names.find((name) => name?.trim());
    return `The page is ${location.pathname}.\nButtons and links: ${shown((e) => e.matches("button, a, [role=button]"), (e) => first(clickNames(e)))}`
      + `\nFields: ${shown(isField, (e) => first(fieldNames(e)))}\nText:\n${document.body.innerText.slice(0, 1200)}`;
  }

  const nameOf = (type) => {
    if (typeof type === "function") return type.displayName || type.name;
    return type && typeof type === "object" ? type.displayName || nameOf(type.render ?? type.type) : undefined;
  };

  /** The outermost elements that a component drew. React calls such a place in the tree a fiber. */
  const drawnBy = (fiber) => {
    const found = [];
    const queue = fiber.child ? [fiber.child] : [];
    for (let next = queue.pop(); next; next = queue.pop()) {
      if (next.sibling) queue.push(next.sibling);
      if (next.stateNode instanceof Element) found.push(next.stateNode);
      else if (next.child) queue.push(next.child);
    }
    const drawn = found.filter(isDrawn);
    // An open dialog also has a cover over the whole page and the button that opened it. The dialog is what counts.
    const dialog = drawn.map((e) => (e.matches("[role=dialog], [role=alertdialog]") ? e : e.querySelector("[role=dialog], [role=alertdialog]"))).find((e) => e && isDrawn(e));
    return dialog ? [dialog] : drawn;
  };

  const around = (elements) => {
    const boxes = elements.map((e) => e.getBoundingClientRect());
    const [left, top] = [Math.min(...boxes.map((box) => box.left)), Math.min(...boxes.map((box) => box.top))];
    return { left, top, width: Math.max(...boxes.map((box) => box.right)) - left, height: Math.max(...boxes.map((box) => box.bottom)) - top };
  };

  let pictured = new Map();

  /** The size of the largest copy of each component on the page. */
  function components(names) {
    const wanted = new Set(names);
    pictured = new Map();
    const sizes = {};
    const add = (name, fiber) => {
      if (!wanted.has(name)) return;
      const elements = drawnBy(fiber);
      if (elements.length === 0) return;
      const { width, height } = around(elements);
      const size = Math.min(width, innerWidth) * Math.min(height, innerHeight);
      if (width < 8 || height < 8 || size <= (sizes[name] ?? 0)) return;
      sizes[name] = size;
      pictured.set(name, elements);
    };
    for (const e of [document, ...all()]) {
      const key = Object.keys(e).find((key) => key.startsWith("__reactContainer$"));
      const root = key && e[key]?.stateNode?.current;
      const queue = root ? [root] : [];
      for (let fiber = queue.pop(); fiber; fiber = queue.pop()) {
        if (fiber.sibling) queue.push(fiber.sibling);
        if (fiber.child) queue.push(fiber.child);
        add(nameOf(fiber.type), fiber);
        // Components that ran on the server left only their names.
        for (const info of fiber._debugInfo ?? []) if (info.name) add(info.name, { child: { ...pick(fiber), sibling: null } });
      }
    }
    return sizes;
  }
  const pick = ({ stateNode, child }) => ({ stateNode, child });

  /** Scrolls to a component and says where it is in the window. */
  function frame(name) {
    const elements = pictured.get(name)?.filter((e) => e.isConnected);
    if (!elements?.length) return null;
    elements[0].scrollIntoView({ block: "nearest", inline: "nearest", behavior: "instant" });
    const { left, top, width, height } = around(elements);
    const [x, y] = [Math.max(0, left), Math.max(0, top)];
    const [right, bottom] = [Math.min(innerWidth, left + width), Math.min(innerHeight, top + height)];
    return right - x < 4 || bottom - y < 4 ? null : [x, y, right - x, bottom - y];
  }

  const isMenu = (e) => ["menu", "true"].includes(e.getAttribute("aria-haspopup"));
  const lists = {
    /** What shows more of the page when it is pressed. */
    openers: () => all().filter((e) => (e.matches("[role=tab], [aria-haspopup=dialog]") || isMenu(e)) && isDrawn(e) && !e.matches(":disabled")),
    /** What is in the menu that is open now. Signing out would end the tour. */
    entries: () => all().filter((e) => e.matches("[role=menuitem]") && isDrawn(e) && !/(log|sign)[\s-]?(out|off)/i.test(e.innerText)),
  };
  /** Equal buttons in the rows of a table count as one. */
  const openers = () => lists.openers().map((e) => `${e.tagName} ${e.className} ${clean(e.innerText)}`);
  const press = (list, index) => {
    const e = lists[list]()[index];
    if (!e) return null;
    show(e);
    return middle(e.getBoundingClientRect());
  };

  const isLeftOut = (e) => { for (; e; e = parent(e)) if (e.getAttribute("aria-hidden") === "true" || e.matches(":disabled, [aria-disabled=true], [inert]")) return true; return false; };
  /** Where an element is, in words that stay the same when the page is opened again. */
  const placeOf = (e) => {
    const kind = { A: "A link", IMG: "A picture", BUTTON: "A button", INPUT: "A field", TEXTAREA: "A field", SELECT: "A list" }[e.tagName] ?? (e.getAttribute("role") === "button" ? "A button" : `A <${e.tagName.toLowerCase()}>`);
    const key = Object.keys(e).find((key) => key.startsWith("__reactFiber$"));
    for (let fiber = key && e[key]; fiber; fiber = fiber.return) {
      const name = nameOf(fiber.type);
      if (name) return `${kind} in ${name}`;
    }
    for (let near = parent(e); near; near = parent(near)) if (clean(near.innerText)) return `${kind} near "${near.innerText.replace(/\s+/g, " ").trim().slice(0, 40)}"`;
    return kind;
  };

  const pixel = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
  const colors = new Map();
  /** Red, green and blue up to 255, and how opaque it is up to 1. Colors come in many notations. */
  const colorOf = (text) => {
    if (!colors.has(text)) {
      pixel.clearRect(0, 0, 1, 1);
      pixel.fillStyle = text;
      pixel.fillRect(0, 0, 1, 1);
      const [r, g, b, a] = pixel.getImageData(0, 0, 1, 1).data;
      colors.set(text, [r, g, b, a / 255]);
    }
    return colors.get(text);
  };
  const over = ([r, g, b, a], below) => [r, g, b].map((value, index) => value * a + below[index] * (1 - a));
  const light = (color) => {
    const [r, g, b] = color.map((value) => (value / 255 <= 0.04045 ? value / 255 / 12.92 : ((value / 255 + 0.055) / 1.055) ** 2.4));
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  /** How much the text differs from what is behind it. Nothing when that is a picture, or when the text is covered. */
  const contrastOf = (e, text) => {
    const { x, y } = middle(textBox(e, text));
    const stack = stackAt(x, y);
    const index = stack.indexOf(e);
    if (index < 0 || stack.slice(0, index).some((cover) => !isWithin(cover, e) && isOpaque(cover))) return null;
    const layers = [];
    for (const below of stack.slice(index)) {
      const { backgroundColor, backgroundImage } = getComputedStyle(below);
      if (backgroundImage !== "none" || ["IMG", "VIDEO", "CANVAS", "IFRAME", "PICTURE"].includes(below.tagName) || below.ownerSVGElement) return null;
      layers.push(colorOf(backgroundColor));
      if (layers.at(-1)[3] === 1) break;
    }
    const behind = layers.reduceRight((below, layer) => over(layer, below), [255, 255, 255]);
    let opacity = 1;
    for (let outer = e; outer; outer = parent(outer)) opacity *= Number(getComputedStyle(outer).opacity);
    const [r, g, b, a] = colorOf(getComputedStyle(e).color);
    const [one, other] = [light(over([r, g, b, a * opacity], behind)), light(behind)];
    return (Math.max(one, other) + 0.05) / (Math.min(one, other) + 0.05);
  };

  /** What makes the page hard to use for somebody who sees badly, listens to it, or has a small screen. */
  function obstacles() {
    const MOST = 30;
    const found = new Map();
    const add = (kind, what, detail = "") => { if (found.size < MOST && !found.has(`${kind} ${what}`)) found.set(`${kind} ${what}`, { kind, what, detail }); };
    const page = document.documentElement;
    const elements = all().filter((e) => isDrawn(e) && !isLeftOut(e));
    const width = page.clientWidth;
    if (document.scrollingElement.scrollWidth > width + 1) {
      const sticksOut = (e) => e.getBoundingClientRect().right + scrollX > width + 1;
      const scrolls = (e) => { for (e = parent(e); e && e !== document.body; e = parent(e)) if (getComputedStyle(e).overflowX !== "visible") return true; return false; };
      const widest = elements.filter((e) => e !== page && e !== document.body && sticksOut(e) && !scrolls(e));
      for (const e of widest.filter((e) => !widest.includes(parent(e))).slice(0, 3)) add("cut", placeOf(e), `It ends ${Math.round(e.getBoundingClientRect().right + scrollX - width)} pixels outside of the screen.`);
      if (widest.length === 0) add("cut", "The page");
    }
    for (const e of elements) {
      const says = (names) => names.some((name) => clean(name));
      if (e.matches("button, a[href], [role=button]") && !says([...clickNames(e).filter((name) => name !== e.dataset.testid), ...[...e.querySelectorAll("img, [aria-label], svg title")].map((inner) => inner.getAttribute("alt") ?? inner.getAttribute("aria-label") ?? inner.textContent)])) add("name", placeOf(e));
      if (e.matches("input:not([type=hidden], [type=submit], [type=button], [type=reset], [type=image]), textarea, select") && !says([...[...(e.labels ?? [])].map((label) => label.innerText), e.getAttribute("aria-label"), named(e, "aria-labelledby"), e.title, e.placeholder])) add("label", placeOf(e));
      if (e.matches("img:not([alt], [role=presentation], [role=none], [aria-label], [aria-labelledby])")) add("picture", placeOf(e));
      const text = [...e.childNodes].filter((node) => node.nodeType === Node.TEXT_NODE).map((node) => clean(node.data)).find((text) => /[\p{L}\p{N}]/u.test(text));
      if (!text || e.ownerSVGElement || ["SCRIPT", "STYLE", "OPTION", "NOSCRIPT"].includes(e.tagName)) continue;
      const { fontSize, fontWeight } = getComputedStyle(e);
      const isLarge = parseFloat(fontSize) >= 24 || (parseFloat(fontSize) >= 18.66 && Number(fontWeight) >= 700);
      const needed = isLarge ? 3 : 4.5;
      const contrast = contrastOf(e, text);
      if (contrast !== null && contrast < needed - 0.05) add("contrast", e.innerText.replace(/\s+/g, " ").trim().slice(0, 60), `${contrast.toFixed(1)} to 1, and ${needed} to 1 is needed.`);
    }
    return [...found.values()];
  }

  window.open = (url) => { if (url) location.href = url; return window; };
  // A page that defines the same name cannot take over the demo by accident.
  Object.defineProperty(window, "__fastproj", { value: Object.freeze({ see, reach, startFilling, isFilled, summary, components, frame, obstacles, openers, entries: lists.entries, press }) });
})();
