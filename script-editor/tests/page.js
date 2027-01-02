// What the screen tests can do in the window. Things are found by the words Jon sees, and
// using something fails when it is hidden or something else lies on top of it.
// `tests/screens.rs` puts this in front of each step.

const tidy = (text) => (text ?? "").replace(/\s+/g, " ").trim();
const name = (el) => tidy(el.getAttribute("aria-label") ?? el.innerText);
const shown = (el) => el.checkVisibility({ visibilityProperty: true }) && el.getClientRects().length > 0;
const sleep = (time) => new Promise((done) => setTimeout(done, time));

/** Tries again until it works, as someone would wait for it to appear. */
async function patiently(step) {
  const end = Date.now() + 6000;
  for (;;) {
    try {
      return { ok: (await step()) ?? null };
    } catch (error) {
      if (Date.now() > end) return { error: error.message };
    }
    await sleep(25);
  }
}

/** A part of the window by its name, or the scene with that title. */
function part(within) {
  if (!within) return document.body;
  const found = [...document.querySelectorAll("[aria-label]")].filter((el) => name(el) === within && shown(el));
  if (found.length !== 1) throw new Error(`${found.length} parts are called “${within}”`);
  return found[0].closest("section") ?? found[0];
}

function only(found, what, all) {
  if (found.length === 1) return found[0];
  throw new Error(`${found.length} × ${what}. There are: ${all.join(" | ")}`);
}

/** Brings it into view and makes sure it can be touched. */
function reach(el) {
  const top = () => {
    const box = el.getBoundingClientRect();
    return document.elementFromPoint(box.left + box.width / 2, box.top + box.height / 2);
  };
  const free = () => el.contains(top());
  if (!free()) el.scrollIntoView({ block: "center" });
  if (!free()) throw new Error(`“${name(el)}” can't be reached: ${top()?.outerHTML.slice(0, 120) ?? "it is outside the window"}`);
  return el;
}

const press = (button, within) =>
  patiently(() => {
    const all = [...part(within).querySelectorAll("button, summary")].filter(shown);
    const el = reach(only(all.filter((el) => name(el) === button), `the button “${button}”`, all.map(name)));
    if (el.disabled) throw new Error(`“${button}” can't be pressed now`);
    const mouse = { bubbles: true, cancelable: true, view: window };
    el.dispatchEvent(new MouseEvent("mousedown", mouse));
    el.dispatchEvent(new MouseEvent("mouseup", mouse));
    el.click();
  });

/** Presses a button twice, without waiting for what the first time does. */
const twice = (button) =>
  patiently(() => {
    const all = [...document.querySelectorAll("button")].filter(shown);
    const el = reach(only(all.filter((el) => name(el) === button), `the button “${button}”`, all.map(name)));
    el.click();
    el.click();
  });

/** Presses the button whose words start with this. */
const pressStart = (start, within) =>
  patiently(async () => {
    const all = [...part(within).querySelectorAll("button")].filter(shown);
    const el = only(all.filter((el) => name(el).startsWith(start)), `a button that starts with “${start}”`, all.map(name));
    const done = await press(name(el), within);
    if (done.error) throw new Error(done.error);
  });

/** The box under a label. */
function box(label) {
  const all = [...document.querySelectorAll("label")].filter(shown);
  const words = (el) => tidy(el.firstChild?.nodeType === Node.TEXT_NODE ? [...el.childNodes].filter((n) => n.nodeType === Node.TEXT_NODE).map((n) => n.data).join("") : name(el));
  const el = only(all.filter((el) => words(el) === label), `the box “${label}”`, all.map(words));
  return el.querySelector("input, textarea, select");
}

const fill = (label, text) =>
  patiently(() => {
    const el = reach(box(label));
    el.focus();
    el.select();
    // As typing does, unlike setting the value
    document.execCommand(text ? "insertText" : "delete", false, text);
    if (el.value !== text) throw new Error(`“${label}” says “${el.value}”`);
  });

const choose = (label, choice) =>
  patiently(async () => {
    const el = reach(box(label));
    const free = el.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }));
    if (!free) throw new Error(`“${label}” doesn't open`);
    const all = [...el.options];
    el.value = only(all.filter((o) => tidy(o.text) === choice), `the choice “${choice}”`, all.map((o) => tidy(o.text))).value;
    for (const type of ["input", "change"]) el.dispatchEvent(new Event(type, { bubbles: true }));
    // What the app shows after it has heard of it
    await sleep(100);
    const now = tidy(el.selectedOptions[0]?.text);
    if (el.isConnected && now !== choice) throw new Error(`“${label}” went back to “${now}”`);
  });

/** Puts a tick in a small box, or takes it away. */
const tick = (label) => patiently(() => reach(box(label)).click());

const value = (label) =>
  patiently(() => {
    const el = box(label);
    return el.options ? tidy(el.selectedOptions[0]?.text) : el.value;
  });

const words = () => tidy(document.body.innerText).toLowerCase();
const sees = (text) =>
  patiently(() => {
    if (!words().includes(text.toLowerCase())) throw new Error(`“${text}” isn't on the screen. There is: ${words()}`);
  });
const gone = (text) =>
  patiently(() => {
    if (words().includes(text.toLowerCase())) throw new Error(`“${text}” is still on the screen`);
  });

/** Puts the cursor at the end of a scene. */
const write = (scene) =>
  patiently(() => {
    const el = reach(part(scene).querySelector(".scene-text"));
    el.focus();
    const range = document.createRange();
    range.selectNodeContents(el.lastElementChild);
    range.collapse(false);
    getSelection().removeAllRanges();
    getSelection().addRange(range);
  });
/** Types letters where the cursor is. */
const type = (text) =>
  patiently(async () => {
    for (const letter of text) document.execCommand("insertText", false, letter);
  });
const key = (key) =>
  patiently(() => {
    const event = { key, bubbles: true, cancelable: true };
    const free = (document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent("keydown", event));
    if (free && key === "Enter") document.execCommand("insertParagraph");
  });
/** Selects words in a scene, as with the mouse or a finger. */
const pick = (scene, first, last = first) =>
  patiently(() => {
    const el = part(scene).querySelector(".scene-text");
    const at = (text, end) => {
      const line = [...el.children].find((p) => p.textContent.includes(text));
      if (!line) throw new Error(`“${text}” isn't in “${scene}”`);
      const start = line.textContent.indexOf(text);
      return [line.firstChild, end ? start + text.length : start];
    };
    const [from, to] = [at(first, false), at(last, true)];
    el.focus();
    getSelection().setBaseAndExtent(...from, ...to);
  });
/** Right-clicks on the title of a scene, or presses it long. */
const hold = (scene) =>
  patiently(() => {
    const title = reach(part(scene).querySelector(".scene-title"));
    const free = title.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
    if (free) throw new Error("The menu of the browser would open too");
  });
/** Exactly these words have this colour: of a note, of what is looked for, or of where the search is. */
const coloured = (colour, words) =>
  patiently(() => {
    const now = [...CSS.highlights.get(colour)].map(String);
    if (JSON.stringify(now.sort()) !== JSON.stringify(words.sort())) throw new Error(`What is coloured: ${now.join(" | ")}`);
  });
const noted = (words) => coloured("noted", words);
/** These words of the script are on the screen, with nothing over them. */
const inSight = (words) =>
  patiently(() => {
    const found = [...document.querySelectorAll(".scene-text p")].filter((p) => p.textContent === words && shown(p));
    const line = only(found, `the line “${words}”`, []);
    const box = line.getBoundingClientRect();
    if (!line.contains(document.elementFromPoint(box.left + box.width / 2, box.top + box.height / 2))) throw new Error(`“${words}” is out of sight`);
  });
/** Presses a key together with Ctrl. */
const ctrl = (key) =>
  patiently(() => {
    const event = { key, ctrlKey: true, bubbles: true, cancelable: true };
    const free = (document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent("keydown", event));
    if (free) throw new Error(`Ctrl+${key} does nothing`);
  });
/** The keyboard is in the box under this label. */
const inBox = (label) =>
  patiently(() => {
    if (document.activeElement !== box(label)) throw new Error(`The keyboard isn't in “${label}”`);
  });
/** The cursor stands right after these words, with nothing selected. */
const after = (words) =>
  patiently(() => {
    const { anchorNode, anchorOffset, isCollapsed } = getSelection();
    const now = anchorNode?.textContent.slice(0, anchorOffset);
    if (!isCollapsed || now !== words) throw new Error(`The cursor is after “${now}”`);
  });
/** The panel marks these words as the ones at the cursor, and they are in sight. */
const near = (words) =>
  patiently(() => {
    const speech = only([...document.querySelectorAll(".speech[data-near]")], "a speech at the cursor", []);
    if (tidy(speech.innerText) !== words) throw new Error(`The cursor is at “${tidy(speech.innerText)}”`);
    const box = speech.getBoundingClientRect();
    if (!speech.contains(document.elementFromPoint(box.left + 20, box.top + box.height / 2))) throw new Error(`“${words}” is out of sight`);
  });
