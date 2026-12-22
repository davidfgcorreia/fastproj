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

  window.open = (url) => { if (url) location.href = url; return window; };
  // A page that defines the same name cannot take over the demo by accident.
  Object.defineProperty(window, "__fastproj", { value: Object.freeze({ see, reach, startFilling, isFilled, summary }) });
})();
