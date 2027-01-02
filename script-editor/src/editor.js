// The typing area. It runs inside the window for as long as the app does.
//
// Each scene is one editable area holding one <p data-type> per screenplay line. The
// window handles typing inside a line; anything that adds, joins or removes lines goes
// through `apply`, which redraws the scene from its lines. Rust reads and writes the files:
// it sends the lines of a scene, and gets them back after every change.
//
// A line is { kind, text, from }. `from` is Rust's note of how the line looked in the file;
// it is only passed along.

const NEXT_KIND = {
  scene: "action", action: "action", character: "dialogue", parenthetical: "dialogue",
  dialogue: "action", transition: "scene", "act-break": "scene",
};
const TAB_ORDER = ["action", "character", "parenthetical", "dialogue", "transition", "scene"];
const CLIPBOARD = "application/x-wready-script";

const scenes = new Map(); // id -> { id, el, lines }
const origin = new WeakMap(); // the line each <p> was drawn from
// Android's keyboard changes a word in place while it is being typed, and only says so afterwards
const android = /Android/.test(navigator.userAgent);
const narrow = matchMedia("(max-width: 700px)");
const undoStack = [];
const redoStack = [];
let caretBefore = null;
let typing = { key: "", at: 0 };

const tell = (message) => dioxus.send(message);
const areas = () => [...document.querySelectorAll(".scene-text")].filter((el) => !el.closest("[hidden]"));
const usable = (scene) => scenes.get(scene.id) === scene && scene.el.isConnected && !scene.el.closest("[hidden]");
function sceneOf(node) {
  const element = node instanceof Element ? node : node?.parentElement;
  const scene = scenes.get(element?.closest(".scene-text")?.dataset.scene);
  return scene?.el.isConnected ? scene : undefined;
}
function withBrackets(text) {
  const inner = text.trim().replace(/^\(/, "").replace(/\)$/, "").trim();
  return inner ? `(${inner})` : "";
}

/* ── Page and lines ── */

function draw(scene) {
  if (!scene.lines.length) scene.lines = [{ kind: "action", text: "" }];
  scene.el.replaceChildren(...scene.lines.map((line) => {
    const p = document.createElement("p");
    p.dataset.type = line.kind;
    if (line.text) p.textContent = line.text;
    else p.append(document.createElement("br"));
    origin.set(p, line);
    return p;
  }));
  mark(scene);
}

function read(scene) {
  return [...scene.el.children].map((p) => ({
    kind: p.dataset.type ?? "action",
    text: (p.textContent ?? "").replace(/\n/g, " "),
    from: origin.get(p)?.from,
  }));
}

/* ── Cursor ── */

function pointAt(scene, node, offset) {
  const lines = [...scene.el.children];
  if (node === scene.el) {
    if (offset < lines.length) return { line: offset, offset: 0 };
    return { line: lines.length - 1, offset: lines.at(-1)?.textContent.length ?? 0 };
  }
  const line = lines.findIndex((p) => p.contains(node));
  const range = document.createRange();
  range.selectNodeContents(lines[line]);
  range.setEnd(node, offset);
  return { line, offset: range.toString().length };
}

function selected(scene) {
  const selection = getSelection();
  if (!selection.rangeCount) return null;
  const range = selection.getRangeAt(0);
  if (!scene.el.contains(range.startContainer) || !scene.el.contains(range.endContainer)) return null;
  return {
    start: pointAt(scene, range.startContainer, range.startOffset),
    end: pointAt(scene, range.endContainer, range.endOffset),
  };
}

function domPoint(scene, { line, offset }) {
  const p = scene.el.children[Math.min(line, scene.el.children.length - 1)];
  const walker = document.createTreeWalker(p, NodeFilter.SHOW_TEXT);
  let left = offset;
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    if (left <= node.length) return [node, left];
    left -= node.length;
  }
  return [p, p.textContent ? p.childNodes.length : 0];
}

function select(scene, start, end = start) {
  scene.el.focus({ preventScroll: true });
  getSelection().setBaseAndExtent(...domPoint(scene, start), ...domPoint(scene, end));
  scene.el.children[end.line]?.scrollIntoView({ block: "nearest" });
}

/* ── Notes ── */

let spots = []; // the words with a note: { id, words, before }
let found = new Map(); // scene id -> the words that are looked for: { line, start, end, now }
const marked = new Map(); // scene id -> the ranges of all of those, each with its colour
// Coloured without touching the lines, so it can't get into the script
const colours = globalThis.CSS?.highlights &&
  Object.fromEntries(["noted", "found", "found-now"].map((name, priority) => {
    const colour = new Highlight();
    colour.priority = priority;
    CSS.highlights.set(name, colour);
    return [name, colour];
  }));

const flat = (scene) => scene.lines.map((line) => line.text).join("\n");

/** Where the words of a note are now. Of several, the one with the same text before it. */
function find(scene, { words, before }) {
  const text = flat(scene).toLowerCase();
  const [wanted, lead] = [words.toLowerCase(), before.toLowerCase()];
  let best = -1;
  let most = -1;
  for (let at = text.indexOf(wanted); at >= 0; at = text.indexOf(wanted, at + 1)) {
    let same = 0;
    while (same < lead.length && lead[lead.length - 1 - same] === text[at - 1 - same]) same++;
    if (same > most) [best, most] = [at, same];
  }
  if (best < 0) return null;
  const point = (offset) => {
    let line = 0;
    while (offset > scene.lines[line].text.length) offset -= scene.lines[line++].text.length + 1;
    return { line, offset };
  };
  return { start: point(best), end: point(best + words.length) };
}

function mark(scene) {
  if (!colours) return;
  for (const [colour, range] of marked.get(scene.id) ?? []) colour.delete(range);
  const places = [
    ...spots.filter((spot) => spot.id === scene.id).map((spot) => ["noted", find(scene, spot)]),
    ...(found.get(scene.id) ?? []).map(({ line, start, end, now }) =>
      [now ? "found-now" : "found", { start: { line, offset: start }, end: { line, offset: end } }]),
  ];
  const ranges = places.filter(([, place]) => place).map(([name, { start, end }]) => {
    const range = document.createRange();
    range.setStart(...domPoint(scene, start));
    range.setEnd(...domPoint(scene, end));
    return [colours[name], range];
  });
  marked.set(scene.id, ranges);
  for (const [colour, range] of ranges) colour.add(range);
}

/** The selected words, without the spaces around them. */
function chosen() {
  const scene = sceneOf(getSelection().anchorNode);
  const range = scene && selected(scene);
  if (!range) return null;
  const text = flat(scene);
  const place = ({ line, offset }) =>
    scene.lines.slice(0, line).reduce((sum, { text }) => sum + text.length + 1, offset);
  const [from, to] = [place(range.start), place(range.end)];
  const words = text.slice(from, to);
  const start = from + words.search(/\S|$/);
  if (!words.trim()) return null;
  return { id: scene.id, spot: { words: words.trim(), before: text.slice(Math.max(0, start - 40), start) } };
}

const noteButton = document.createElement("button");
noteButton.type = "button";
noteButton.className = "note-button";
noteButton.textContent = "Note";
noteButton.setAttribute("aria-label", "Note on these words");
noteButton.hidden = true;
document.body.append(noteButton);
let pointing = false; // while the mouse is still selecting
let offer = 0;

/** Shows the button under the end of the selection once it stays the same for a moment. */
function offerNote() {
  clearTimeout(offer);
  noteButton.hidden = true;
  offer = setTimeout(() => {
    const selection = getSelection();
    if (pointing || selection.isCollapsed || !chosen()) return;
    // Where the selection was drawn to is what is on the screen
    const range = document.createRange();
    range.setStart(selection.focusNode, selection.focusOffset);
    const line = selection.focusNode.parentElement.closest("p") ?? selection.focusNode;
    const box = range.getClientRects()[0] ?? line.getBoundingClientRect();
    noteButton.hidden = false;
    // Android has its own handles right under the words
    const top = box.bottom + scrollY + (narrow.matches ? 32 : 6);
    const left = Math.min(box.left, document.documentElement.clientWidth - noteButton.offsetWidth - 8);
    Object.assign(noteButton.style, { top: `${top}px`, left: `${Math.max(8, left)}px` });
  }, 150);
}
document.addEventListener("selectionchange", offerNote);
document.addEventListener("pointerdown", () => { pointing = true; }, true);
for (const type of ["pointerup", "pointercancel"]) {
  document.addEventListener(type, () => {
    pointing = false;
    if (noteButton.hidden) offerNote();
  }, true);
}
noteButton.addEventListener("mousedown", (event) => event.preventDefault()); // keeps the words selected
noteButton.addEventListener("click", () => {
  const note = chosen();
  noteButton.hidden = true;
  if (!note) return;
  getSelection().collapseToEnd();
  tell({ note });
});
// A right-click, or a long press on a phone
document.addEventListener("contextmenu", (event) => {
  const title = event.target.closest?.("[data-title]");
  if (!title) return;
  event.preventDefault();
  tell({ note: { id: title.dataset.title, spot: null } });
});

const isCaret = ({ start, end }) => start.line === end.line && start.offset === end.offset;

/* ── Changes ── */

/** Records what the page now says. `key` groups one run of typing into one undo step. */
function commit(scene, key = "") {
  const lines = read(scene);
  const same = lines.length === scene.lines.length &&
    lines.every((l, i) => l.text === scene.lines[i].text && l.kind === scene.lines[i].kind);
  if (same) return;
  const now = Date.now();
  if (!key || key !== typing.key || now - typing.at > 1500) remember(scene);
  typing = { key, at: now };
  redoStack.length = 0;
  changed(scene, lines);
  mark(scene);
}

function remember(scene) {
  undoStack.push({ scene, lines: scene.lines, caret: caretBefore });
  if (undoStack.length > 1000) undoStack.shift();
}

function changed(scene, lines) {
  scene.lines = lines;
  tell({ changed: { id: scene.id, lines } });
}

/** Redraws a scene from new lines as one undo step. */
function apply(scene, lines, start, end = start) {
  remember(scene);
  redoStack.length = 0;
  typing.key = "";
  changed(scene, lines);
  draw(scene);
  select(scene, start, end);
}

/** Undo and redo work on the scenes in view. */
function travel(from, to) {
  const at = from.findLastIndex((step) => usable(step.scene));
  if (at < 0) return;
  const [{ scene, lines, caret }] = from.splice(at, 1);
  to.push({ scene, lines: scene.lines, caret: selected(scene) });
  typing.key = "";
  changed(scene, lines);
  draw(scene);
  if (caret) select(scene, caret.start, caret.end);
}

/**
 * The scene's lines with the selection replaced by text or by lines. `openStart` and
 * `openEnd` say that the first or last of those lines is only a part of one, so it joins
 * the text it lands next to.
 */
function replaced(scene, { start, end }, insert, { openStart = false, openEnd = false } = {}) {
  const lines = [...scene.lines];
  const first = lines[start.line];
  const last = lines[end.line];
  const head = first.text.slice(0, start.offset);
  const rest = last.text.slice(end.offset);
  const count = end.line - start.line + 1;

  if (typeof insert === "string") {
    // With nothing left of the first line, what remains is the last line, so it stays that kind.
    const keep = head || !rest ? first : last;
    lines.splice(start.line, count, { ...keep, text: head + insert + rest });
    return { lines, caret: { line: start.line, offset: head.length + insert.length } };
  }
  const added = insert.map((line) => ({ ...line }));
  if (head && openStart) added[0] = { ...first, text: head + added[0].text };
  else if (head) added.unshift({ ...first, text: head });
  const line = start.line + added.length - 1;
  const { length } = added.at(-1).text;
  if (rest && openEnd) added.at(-1).text += rest;
  else if (rest) added.push({ kind: last.kind, text: rest });
  lines.splice(start.line, count, ...added);
  return { lines, caret: { line, offset: length } };
}

function enter(scene, range) {
  const { lines, caret } = isCaret(range)
    ? { lines: [...scene.lines], caret: range.start }
    : replaced(scene, range, "");
  const { line, offset } = caret;
  const now = lines[line];
  const bare = now.kind === "parenthetical" ? now.text.replace(/[()]/g, "") : now.text;

  if (!bare.trim() && now.kind !== "action") {
    lines[line] = { ...now, kind: "action", text: "" };
    return apply(scene, lines, { line, offset: 0 });
  }
  const closing = now.kind === "parenthetical" && now.text.slice(offset) === ")";
  if (offset >= now.text.length || closing) {
    lines.splice(line + 1, 0, { kind: NEXT_KIND[now.kind], text: "" });
  } else if (offset === 0) {
    lines.splice(line, 0, { kind: "action", text: "" });
  } else {
    // The space at the split stays on the first line, so joining them again restores it.
    const split = offset + now.text.slice(offset).search(/\S|$/);
    lines.splice(line, 1,
      { ...now, text: now.text.slice(0, split) },
      { kind: now.kind, text: now.text.slice(split) });
  }
  apply(scene, lines, { line: line + 1, offset: 0 });
}

/** Joins a line to the one above it. */
function join(scene, line) {
  const lines = [...scene.lines];
  const [above, below] = [lines[line - 1], lines[line]];
  if (!above || !below) return;
  lines.splice(line - 1, 2, above.text ? { ...above, text: above.text + below.text } : below);
  apply(scene, lines, { line: line - 1, offset: above.text.length });
}

function setKind(scene, range, kind) {
  const lines = scene.lines.map((line, i) => {
    if (i < range.start.line || i > range.end.line || line.kind === kind) return line;
    let { text } = line;
    if (line.kind === "parenthetical") text = text.replace(/^\(|\)$/g, "");
    if (kind === "parenthetical") text = withBrackets(text) || "()";
    return { ...line, kind, text };
  });
  const move = ({ line, offset }) => {
    const [was, is] = [scene.lines[line], lines[line]];
    const shift = (is.kind === "parenthetical") - (was.kind === "parenthetical");
    return { line, offset: Math.max(0, Math.min(offset + shift, is.text.length)) };
  };
  apply(scene, lines, move(range.start), move(range.end));
  report();
}

/** Recognises a line's kind from how it starts, as you type it. */
function recognise(scene) {
  const at = selected(scene)?.start;
  if (!at) return false;
  const p = scene.el.children[at.line];
  const text = p.textContent;
  const kind = p.dataset.type;
  if (kind === "action" && /^(int\.|ext\.|int\.?\/ext)/i.test(text)) p.dataset.type = "scene";
  else if (kind === "action" && /^((SMASH |MATCH |JUMP )?CUT TO|FADE (IN|OUT|TO BLACK)|DISSOLVE TO)[:.]$/.test(text)) {
    p.dataset.type = "transition";
  } else if (kind === "dialogue" && text === "(") {
    p.dataset.type = "parenthetical";
    p.textContent = "()";
    select(scene, { line: at.line, offset: 1 });
  } else return false;
  return true;
}

/* ── Typing ── */

document.addEventListener("beforeinput", (event) => {
  const scene = sceneOf(event.target);
  const range = scene && selected(scene);
  const { inputType } = event;
  const breaks = inputType === "insertParagraph" || inputType === "insertLineBreak";
  if (!range || (event.isComposing && !(android && breaks))) return;
  caretBefore = range;

  if (breaks) {
    event.preventDefault();
    enter(scene, range);
  } else if (inputType === "insertReplacementText") {
    return; // a spelling suggestion
  } else if (/^(insertFrom|format|history)/.test(inputType)) {
    event.preventDefault();
  } else if (range.start.line !== range.end.line && /^(insert|delete)/.test(inputType)) {
    event.preventDefault();
    const { lines, caret } = replaced(scene, range, inputType === "insertText" ? event.data ?? "" : "");
    apply(scene, lines, caret);
  } else if (inputType.startsWith("delete") && isCaret(range)) {
    const { line, offset } = range.start;
    if (inputType.endsWith("Backward") && offset === 0) {
      event.preventDefault();
      join(scene, line);
    } else if (inputType.endsWith("Forward") && offset >= scene.lines[line].text.length) {
      event.preventDefault();
      join(scene, line + 1);
    }
  }
});

document.addEventListener("input", (event) => {
  const scene = sceneOf(event.target);
  if (!scene || (event.isComposing && !android)) return;
  const { inputType } = event;
  if (inputType === "insertText" && recognise(scene)) {
    commit(scene);
    report();
  } else commit(scene, `${inputType}:${scene.id}:${selected(scene)?.start.line}`);
});
document.addEventListener("compositionend", (event) => {
  const scene = sceneOf(event.target);
  if (!scene) return;
  if (android && recognise(scene)) report();
  commit(scene);
});

document.addEventListener("keydown", (event) => {
  const command = event.ctrlKey || event.metaKey;
  const key = event.key.toLowerCase();
  if (command && (key === "s" || key === "p")) {
    event.preventDefault();
    tell(key === "s" ? "save" : "pdf");
    return;
  }
  if (command && key === "f") {
    event.preventDefault();
    const words = chosen()?.spot.words;
    tell({ find: words && !words.includes("\n") ? words : null });
    return;
  }
  if (key === "escape") tell("escape");
  if (event.target.closest?.("input, select, textarea")) return;
  if (command && (key === "z" || key === "y")) {
    event.preventDefault();
    if (key === "y" || event.shiftKey) travel(redoStack, undoStack);
    else travel(undoStack, redoStack);
    return;
  }

  const scene = sceneOf(event.target);
  const range = scene && selected(scene);
  if (!range || command || event.altKey) return;
  if (event.key === "Tab") {
    event.preventDefault();
    caretBefore = range;
    const now = TAB_ORDER.indexOf(scene.lines[range.start.line].kind);
    const step = event.shiftKey ? -1 : 1;
    setKind(scene, range, TAB_ORDER[(now + step + TAB_ORDER.length) % TAB_ORDER.length]);
  } else if (event.key.startsWith("Arrow") && !event.shiftKey && isCaret(range)) {
    crossScenes(event, scene, range.start);
  }
});

/** Lets the arrow keys walk from one scene into the next. */
function crossScenes(event, scene, { line, offset }) {
  const p = scene.el.children[line];
  const caret = getSelection().getRangeAt(0).getClientRects()[0] ?? p.getBoundingClientRect();
  const box = p.getBoundingClientRect();
  const up = line === 0 &&
    ((event.key === "ArrowUp" && caret.top - box.top < caret.height * 0.8) || (event.key === "ArrowLeft" && offset === 0));
  const down = line === scene.lines.length - 1 &&
    ((event.key === "ArrowDown" && box.bottom - caret.bottom < caret.height * 0.8) ||
      (event.key === "ArrowRight" && offset === scene.lines[line].text.length));
  if (!up && !down) return;
  const all = areas();
  const next = sceneOf(all[all.indexOf(scene.el) + (up ? -1 : 1)]);
  if (!next) return;
  event.preventDefault();
  const target = up ? next.lines.length - 1 : 0;
  select(next, { line: target, offset: up ? next.lines[target].text.length : 0 });
}

/* ── Copy and paste ── */

function copy(event) {
  const scene = sceneOf(event.target);
  const range = scene && selected(scene);
  if (!range || isCaret(range)) return;
  const { start, end } = range;
  const lines = scene.lines.slice(start.line, end.line + 1).map(({ kind, text }, i, all) => ({
    kind,
    text: text.slice(i === 0 ? start.offset : 0, i === all.length - 1 ? end.offset : undefined),
  }));
  event.preventDefault();
  event.clipboardData.setData("text/plain", lines.map((l) => l.text).join("\n"));
  const openStart = start.offset > 0;
  const openEnd = end.offset < scene.lines[end.line].text.length;
  event.clipboardData.setData(CLIPBOARD, JSON.stringify({ lines, openStart, openEnd }));
  if (event.type !== "cut") return;
  caretBefore = range;
  const { lines: left, caret } = replaced(scene, range, "");
  apply(scene, left, caret);
}
document.addEventListener("copy", copy);
document.addEventListener("cut", copy);

function insert(lines, open) {
  const scene = sceneOf(getSelection().anchorNode);
  const range = scene && selected(scene);
  if (!range || !lines.length) return;
  caretBefore = range;
  const { lines: all, caret } = replaced(scene, range, lines.length === 1 ? lines[0].text : lines, open);
  apply(scene, all, caret);
}
document.addEventListener("paste", (event) => {
  if (!sceneOf(event.target)) return;
  event.preventDefault();
  const own = event.clipboardData.getData(CLIPBOARD);
  const text = event.clipboardData.getData("text/plain").replace(/\r\n?/g, "\n");
  if (own) {
    const { lines, ...open } = JSON.parse(own);
    insert(lines, open);
  }
  else if (!/\n[^]*\S/.test(text)) insert([{ kind: "action", text: text.replace(/\n/g, "") }]);
  else tell({ paste: text }); // Rust reads it as a script and answers with its lines
});
// A file dropped on the window would open in place of the script
for (const type of ["dragover", "drop"]) document.addEventListener(type, (event) => event.preventDefault());

/* ── The bar and the scene list ── */

let reported = "";
let last = null; // where the cursor was, to go back to after using a form
/** Tells Rust where the cursor is, for the bar, the scene list and the panel beside the page. */
function report() {
  const scene = sceneOf(getSelection().anchorNode);
  const range = scene && selected(scene);
  if (!range) return;
  last = { id: scene.id, ...range };
  const { line } = range.start;
  const kind = scene.lines[line]?.kind ?? "action";
  const place = `${kind} ${line} ${scene.id}`;
  if (reported === place) return;
  const moved = !reported.endsWith(` ${scene.id}`);
  reported = place;
  tell({ at: { id: scene.id, kind, line } });
  if (moved) document.querySelector(`[data-link="${scene.id}"]`)?.scrollIntoView({ block: "nearest" });
}
document.addEventListener("selectionchange", report);

const kindButton = (event) => event.target.closest?.("[data-kind], [data-travel]");
document.addEventListener("mousedown", (event) => {
  // Keeps the cursor in the script, except for boxes, lists and quotes to copy
  const inPanel = event.target.closest?.(".beside") && !event.target.closest("form, label, .quotes");
  if (kindButton(event) || inPanel) event.preventDefault();
});
document.addEventListener("click", (event) => {
  const button = kindButton(event);
  if (button?.dataset.travel === "undo") return travel(undoStack, redoStack);
  if (button?.dataset.travel === "redo") return travel(redoStack, undoStack);
  const scene = button && sceneOf(getSelection().anchorNode);
  const range = scene && selected(scene);
  if (!range) return;
  caretBefore = range;
  setKind(scene, range, button.dataset.kind);
});

/* ── On a phone ── */

/** Reading without a cursor: the scene at the top of the screen is the one the bar shows. */
function reading() {
  if (!narrow.matches || sceneOf(document.activeElement)) return;
  const shown = areas();
  const seen = shown.find((el) => el.getBoundingClientRect().bottom > innerHeight * 0.3) ?? shown.at(-1);
  if (!seen || reported === `reading ${seen.dataset.scene}`) return;
  reported = `reading ${seen.dataset.scene}`;
  tell({ at: { id: seen.dataset.scene, kind: "scene", line: 0 } });
}
// The keyboard takes half of the screen, often the half with the cursor
addEventListener("resize", () => {
  const scene = narrow.matches && sceneOf(document.activeElement);
  const range = scene && selected(scene);
  if (range) scene.el.children[range.end.line]?.scrollIntoView({ block: "nearest" });
});
let scrolled = 0;
document.addEventListener("scroll", () => {
  clearTimeout(scrolled);
  scrolled = setTimeout(reading, 150);
});
// Another episode at the same place on the screen doesn't scroll, but the page changes size
new ResizeObserver(reading).observe(document.body);
if (android) {
  // Android may end an app that isn't in front, so save before that
  document.addEventListener("visibilitychange", () => tell(document.hidden ? "save" : "returned"));
}
/** The phone's back button. Says whether there was something to close. */
window.wreadyBack = () => {
  const open = document.querySelector('[data-open="true"], .mark-form, .scene-form');
  if (open) tell("escape");
  return Boolean(open);
};

/* ── Messages from Rust ── */

/** Finds a scene's area. The window may still be busy adding it. */
async function areaOf(id) {
  for (let tries = 0; tries < 300; tries++) {
    const el = document.querySelector(`.scene-text[data-scene="${id}"]`);
    if (el) return el;
    await new Promise((done) => setTimeout(done, 10));
  }
}

async function load(id, lines) {
  const el = await areaOf(id);
  if (!el) return;
  const known = scenes.get(id);
  if (known?.el === el) {
    // The scene changed in its file. Undo brings the earlier text back.
    caretBefore = null;
    remember(known);
    typing.key = "";
    const range = selected(known);
    known.lines = lines;
    draw(known);
    if (range) select(known, { line: Math.min(range.start.line, known.lines.length - 1), offset: 0 });
    return;
  }
  const scene = { id, el, lines };
  scenes.set(id, scene);
  draw(scene);
}

/** Puts the cursor back in the script. */
function resume(place) {
  const scene = scenes.get(place?.id);
  const fits = ({ line }) => line < scene.lines.length;
  if (scene && usable(scene) && fits(place.start) && fits(place.end)) select(scene, place.start, place.end);
}

tell("ready");
while (true) {
  const message = await dioxus.recv();
  if (message.load) for (const { id, lines } of message.load) await load(id, lines);
  if (message.load) reading();
  if (message.insert) insert(message.insert);
  if (message.spots) {
    spots = message.spots;
    for (const scene of scenes.values()) mark(scene);
  }
  if ("found" in message) {
    const before = found;
    found = Map.groupBy(message.found ?? [], ({ id }) => id);
    for (const id of new Set([...before.keys(), ...found.keys()])) if (scenes.has(id)) mark(scenes.get(id));
    // After the search the cursor goes to what was found last, unless it is in the script
    if (!message.found && !narrow.matches && !sceneOf(document.activeElement)) {
      const [id, place] = [...before].map(([id, all]) => [id, all.find(({ now }) => now)]).find(([, now]) => now) ?? [];
      const at = place && { line: place.line, offset: place.start };
      resume(at ? { id, start: at, end: at } : last);
    }
  }
  if (message.resume && !narrow.matches) resume(last);
  if (message.go) {
    const { id, end, spot, line, offset = 0, look } = message.go;
    await areaOf(id);
    // Wait for the window to show the right episode
    await new Promise((done) => setTimeout(done, 30));
    const scene = scenes.get(id);
    if (!scene || !usable(scene)) continue;
    const start = line < scene.lines.length ? { line, offset } : null;
    const place = spot ? find(scene, spot) : start && { start };
    if (place) {
      if (narrow.matches) {
        document.activeElement?.blur();
        tell("uncover");
        await new Promise((done) => setTimeout(done, 60));
      } else if (!look) select(scene, place.start); // no selection: the next letter would replace the words
      scene.el.children[place.start.line].scrollIntoView({ block: "center" });
      reading();
      continue;
    }
    const last = scene.lines.length - 1;
    if (narrow.matches && !end) {
      // Going somewhere is for reading: a cursor would bring up the keyboard
      document.activeElement?.blur();
      scene.el.closest("section").scrollIntoView({ block: "start" });
      reading();
      continue;
    }
    select(scene, end ? { line: last, offset: scene.lines[last].text.length } : { line: 0, offset: 0 });
    scene.el.closest("section").scrollIntoView({ block: "start" });
  }
}
