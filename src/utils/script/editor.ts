/**
 * The script editor on /write.
 *
 * Each scene is one editable area holding one <p data-type> per screenplay
 * line. The browser handles typing inside a line; anything that adds, joins or
 * removes lines goes through `apply`, which redraws the scene from its blocks.
 * That keeps the page, the undo history and the saved file in agreement.
 */
import {
  estimatePages, parseScene, serialiseScene, withBrackets,
  type Block, type BlockType,
} from "./blocks";

interface Point { line: number; offset: number }
interface Range { start: Point; end: Point }
interface Scene {
  id: string;
  el: HTMLElement;
  version: string;
  tail: string;
  /** The text as last saved. */
  saved: string;
  blocks: Block[];
  pages: number;
  timer?: number;
  saving: boolean;
  error?: string;
  conflict?: { version: string; body: string };
}
interface Snapshot { scene: Scene; blocks: Block[]; caret: Range | null }

const NEXT_TYPE: Record<BlockType, BlockType> = {
  scene: "action", action: "action", character: "dialogue", parenthetical: "dialogue",
  dialogue: "action", transition: "scene", "act-break": "scene",
};
const TAB_ORDER: BlockType[] = ["action", "character", "parenthetical", "dialogue", "transition", "scene"];
const CLIPBOARD = "application/x-wready-script";
const SAVE_DELAY = 700;
const RETRY_DELAY = 4000;

const byId = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

export function startEditor(): void {
  /** The block each line was drawn from: remembers how it looked in the file. */
  const origin = new WeakMap<Element, Block>();
  const undoStack: Snapshot[] = [];
  const redoStack: Snapshot[] = [];
  let caretBefore: Range | null = null;
  let typing = { key: "", at: 0 };

  const status = byId("status");
  const typeButtons = [...document.querySelectorAll<HTMLButtonElement>(".bar-types button")];

  const scenes: Scene[] = JSON.parse(byId("scene-data").textContent!).map(
    ({ id, body, version }: { id: string; body: string; version: string }) => {
      const el = document.querySelector<HTMLElement>(`[data-scene="${id}"]`)!;
      const { blocks, tail } = parseScene(body);
      const scene: Scene = { id, el, version, tail, saved: body, blocks, pages: 0, saving: false };
      draw(scene);
      scene.pages = estimatePages(blocks);
      return scene;
    },
  );
  const sceneOf = (node: Node | null) => scenes.find((s) => node && s.el.contains(node));

  /* ── Page and blocks ─────────────────────────────────────────────────── */

  function draw(scene: Scene): void {
    if (!scene.blocks.length) scene.blocks = [{ type: "action", text: "" }];
    scene.el.replaceChildren(...scene.blocks.map((block) => {
      const p = document.createElement("p");
      p.dataset.type = block.type;
      if (block.text) p.textContent = block.text;
      else p.append(document.createElement("br"));
      origin.set(p, block);
      return p;
    }));
  }

  function read(scene: Scene): Block[] {
    return [...scene.el.children].map((p) => {
      const from = origin.get(p);
      return {
        type: (p as HTMLElement).dataset.type as BlockType,
        text: (p.textContent ?? "").replace(/\n/g, " "),
        gap: from?.gap,
        source: from?.source,
      };
    });
  }

  /* ── Cursor ──────────────────────────────────────────────────────────── */

  function pointAt(scene: Scene, node: Node, offset: number): Point {
    const lines = [...scene.el.children];
    if (node === scene.el) {
      if (offset < lines.length) return { line: offset, offset: 0 };
      return { line: lines.length - 1, offset: lines.at(-1)?.textContent?.length ?? 0 };
    }
    const line = lines.findIndex((p) => p.contains(node));
    const range = document.createRange();
    range.selectNodeContents(lines[line]);
    range.setEnd(node, offset);
    return { line, offset: range.toString().length };
  }

  function selected(scene: Scene): Range | null {
    const selection = getSelection();
    if (!selection?.rangeCount) return null;
    const range = selection.getRangeAt(0);
    if (!scene.el.contains(range.startContainer) || !scene.el.contains(range.endContainer)) return null;
    return {
      start: pointAt(scene, range.startContainer, range.startOffset),
      end: pointAt(scene, range.endContainer, range.endOffset),
    };
  }

  function domPoint(scene: Scene, { line, offset }: Point): [Node, number] {
    const p = scene.el.children[Math.min(line, scene.el.children.length - 1)];
    const walker = document.createTreeWalker(p, NodeFilter.SHOW_TEXT);
    let left = offset;
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const { length } = node as Text;
      if (left <= length) return [node, left];
      left -= length;
    }
    return [p, p.textContent ? p.childNodes.length : 0];
  }

  function select(scene: Scene, start: Point, end: Point = start): void {
    scene.el.focus({ preventScroll: true });
    getSelection()!.setBaseAndExtent(...domPoint(scene, start), ...domPoint(scene, end));
    scene.el.children[end.line]?.scrollIntoView({ block: "nearest" });
  }

  const isCaret = ({ start, end }: Range) => start.line === end.line && start.offset === end.offset;

  /* ── Changes ─────────────────────────────────────────────────────────── */

  /** Records what the page now says. `key` groups one run of typing into one undo step. */
  function commit(scene: Scene, key = ""): void {
    const blocks = read(scene);
    const same = blocks.length === scene.blocks.length &&
      blocks.every((b, i) => b.text === scene.blocks[i].text && b.type === scene.blocks[i].type);
    if (same) return;

    const now = Date.now();
    if (!key || key !== typing.key || now - typing.at > 1500) {
      undoStack.push({ scene, blocks: scene.blocks, caret: caretBefore });
      if (undoStack.length > 1000) undoStack.shift();
    }
    typing = { key, at: now };
    redoStack.length = 0;
    changed(scene, blocks);
  }

  function changed(scene: Scene, blocks: Block[]): void {
    scene.blocks = blocks;
    scene.pages = estimatePages(blocks);
    saveSoon(scene);
    showPages();
  }

  /** Redraws a scene from new blocks as one undo step. */
  function apply(scene: Scene, blocks: Block[], start: Point, end: Point = start): void {
    undoStack.push({ scene, blocks: scene.blocks, caret: caretBefore });
    redoStack.length = 0;
    typing.key = "";
    changed(scene, blocks);
    draw(scene);
    select(scene, start, end);
  }

  function travel(from: Snapshot[], to: Snapshot[]): void {
    const step = from.pop();
    if (!step) return;
    const { scene } = step;
    to.push({ scene, blocks: scene.blocks, caret: selected(scene) });
    typing.key = "";
    changed(scene, step.blocks);
    draw(scene);
    if (step.caret) select(scene, step.caret.start, step.caret.end);
  }

  /** The scene's blocks with the selection replaced by text or by whole lines. */
  function replaced(scene: Scene, { start, end }: Range, insert: string | Block[]) {
    const blocks = [...scene.blocks];
    const first = blocks[start.line];
    const last = blocks[end.line];
    const head = first.text.slice(0, start.offset);
    const rest = last.text.slice(end.offset);
    const count = end.line - start.line + 1;

    if (typeof insert === "string") {
      // With nothing left of the first line, what remains is the last line, so it stays that kind.
      const keep = head || !rest ? first : last;
      blocks.splice(start.line, count, { ...keep, text: head + insert + rest });
      return { blocks, caret: { line: start.line, offset: head.length + insert.length } };
    }
    const lines = [
      ...(head ? [{ ...first, text: head }] : []),
      ...insert,
      ...(rest ? [{ type: last.type, text: rest }] : []),
    ];
    blocks.splice(start.line, count, ...lines);
    const line = start.line + (head ? 1 : 0) + insert.length - 1;
    return { blocks, caret: { line, offset: blocks[line].text.length } };
  }

  function enter(scene: Scene, range: Range): void {
    const { blocks, caret } = isCaret(range)
      ? { blocks: [...scene.blocks], caret: range.start }
      : replaced(scene, range, "");
    const { line, offset } = caret;
    const block = blocks[line];
    const bare = block.type === "parenthetical" ? block.text.replace(/[()]/g, "") : block.text;

    if (!bare.trim() && block.type !== "action") {
      blocks[line] = { ...block, type: "action", text: "" };
      return apply(scene, blocks, { line, offset: 0 });
    }
    const closing = block.type === "parenthetical" && block.text.slice(offset) === ")";
    if (offset >= block.text.length || closing) {
      blocks.splice(line + 1, 0, { type: NEXT_TYPE[block.type], text: "" });
    } else if (offset === 0) {
      blocks.splice(line, 0, { type: "action", text: "" });
    } else {
      // The space at the split stays on the first line, so joining them again restores it.
      const split = offset + block.text.slice(offset).search(/\S|$/);
      blocks.splice(line, 1,
        { ...block, text: block.text.slice(0, split) },
        { type: block.type, text: block.text.slice(split) });
    }
    apply(scene, blocks, { line: line + 1, offset: 0 });
  }

  /** Joins a line to the one above it. */
  function join(scene: Scene, line: number): void {
    const blocks = [...scene.blocks];
    const [above, below] = [blocks[line - 1], blocks[line]];
    if (!above || !below) return;
    const joined = above.text ? { ...above, text: above.text + below.text } : below;
    blocks.splice(line - 1, 2, joined);
    apply(scene, blocks, { line: line - 1, offset: above.text.length });
  }

  function setType(scene: Scene, range: Range, type: BlockType): void {
    const blocks = scene.blocks.map((block, i) => {
      if (i < range.start.line || i > range.end.line || block.type === type) return block;
      let { text } = block;
      if (block.type === "parenthetical") text = text.replace(/^\(|\)$/g, "");
      if (type === "parenthetical") text = withBrackets(text) || "()";
      return { ...block, type, text };
    });
    const move = ({ line, offset }: Point): Point => {
      const [was, is] = [scene.blocks[line], blocks[line]];
      const shift = Number(is.type === "parenthetical") - Number(was.type === "parenthetical");
      return { line, offset: Math.max(0, Math.min(offset + shift, is.text.length)) };
    };
    apply(scene, blocks, move(range.start), move(range.end));
  }

  /** Recognises a line's kind from how it starts, as you type it. */
  function recognise(scene: Scene): boolean {
    const at = selected(scene)?.start;
    if (!at) return false;
    const p = scene.el.children[at.line] as HTMLElement;
    const text = p.textContent ?? "";
    const { type } = p.dataset;
    if (type === "action" && /^(int\.|ext\.|int\.?\/ext)/i.test(text)) p.dataset.type = "scene";
    else if (type === "action" && /^((SMASH |MATCH |JUMP )?CUT TO|FADE (IN|OUT|TO BLACK)|DISSOLVE TO)[:.]$/.test(text)) {
      p.dataset.type = "transition";
    } else if (type === "dialogue" && text === "(") {
      p.dataset.type = "parenthetical";
      p.textContent = "()";
      select(scene, { line: at.line, offset: 1 });
    } else return false;
    return true;
  }

  /* ── Typing ──────────────────────────────────────────────────────────── */

  document.addEventListener("beforeinput", (event) => {
    const scene = sceneOf(event.target as Node);
    const range = scene && selected(scene);
    if (!scene || !range || event.isComposing) return;
    caretBefore = range;
    const { inputType } = event;
    const manyLines = range.start.line !== range.end.line;

    if (inputType === "insertParagraph" || inputType === "insertLineBreak") {
      event.preventDefault();
      enter(scene, range);
    } else if (/^(insertFrom|format|history)/.test(inputType)) {
      event.preventDefault();
    } else if (manyLines && /^(insert|delete)/.test(inputType)) {
      event.preventDefault();
      const { blocks, caret } = replaced(scene, range, inputType === "insertText" ? event.data ?? "" : "");
      apply(scene, blocks, caret);
    } else if (inputType.startsWith("delete") && isCaret(range)) {
      const { line, offset } = range.start;
      if (inputType.endsWith("Backward") && offset === 0) {
        event.preventDefault();
        join(scene, line);
      } else if (inputType.endsWith("Forward") && offset >= scene.blocks[line].text.length) {
        event.preventDefault();
        join(scene, line + 1);
      }
    }
  });

  document.addEventListener("input", (event) => {
    const scene = sceneOf(event.target as Node);
    if (!scene || (event as InputEvent).isComposing) return;
    const { inputType } = event as InputEvent;
    if (inputType === "insertText" && recognise(scene)) commit(scene);
    else commit(scene, `${inputType}:${scene.id}:${selected(scene)?.start.line}`);
  });
  document.addEventListener("compositionend", (event) => {
    const scene = sceneOf(event.target as Node);
    if (scene) commit(scene);
  });

  document.addEventListener("keydown", (event) => {
    const command = event.ctrlKey || event.metaKey;
    const key = event.key.toLowerCase();
    if (command && key === "s") {
      event.preventDefault();
      scenes.forEach(save);
      return;
    }
    if (command && (key === "z" || key === "y")) {
      event.preventDefault();
      if (key === "y" || event.shiftKey) travel(redoStack, undoStack);
      else travel(undoStack, redoStack);
      return;
    }

    const scene = sceneOf(event.target as Node);
    const range = scene && selected(scene);
    if (!scene || !range || command || event.altKey) return;

    if (event.key === "Tab") {
      event.preventDefault();
      caretBefore = range;
      const now = TAB_ORDER.indexOf(scene.blocks[range.start.line].type);
      const step = event.shiftKey ? -1 : 1;
      setType(scene, range, TAB_ORDER[(now + step + TAB_ORDER.length) % TAB_ORDER.length]);
    } else if (event.key.startsWith("Arrow") && !event.shiftKey && isCaret(range)) {
      crossScenes(event, scene, range.start);
    }
  });

  /** Lets the arrow keys walk from one scene into the next. */
  function crossScenes(event: KeyboardEvent, scene: Scene, { line, offset }: Point): void {
    const lastLine = scene.blocks.length - 1;
    const p = scene.el.children[line];
    const caret = getSelection()!.getRangeAt(0).getClientRects()[0] ?? p.getBoundingClientRect();
    const box = p.getBoundingClientRect();
    const up = line === 0 &&
      ((event.key === "ArrowUp" && caret.top - box.top < caret.height * 0.8) || (event.key === "ArrowLeft" && offset === 0));
    const down = line === lastLine &&
      ((event.key === "ArrowDown" && box.bottom - caret.bottom < caret.height * 0.8) ||
        (event.key === "ArrowRight" && offset === scene.blocks[line].text.length));
    const next = scenes[scenes.indexOf(scene) + (up ? -1 : 1)];
    if ((!up && !down) || !next) return;
    event.preventDefault();
    const target = up ? next.blocks.length - 1 : 0;
    select(next, { line: target, offset: up ? next.blocks[target].text.length : 0 });
  }

  /* ── Copy and paste ──────────────────────────────────────────────────── */

  function copy(event: ClipboardEvent): void {
    const scene = sceneOf(event.target as Node);
    const range = scene && selected(scene);
    if (!scene || !range || isCaret(range)) return;
    const { start, end } = range;
    const lines = scene.blocks.slice(start.line, end.line + 1).map(({ type, text }, i, all) => ({
      type,
      text: text.slice(i === 0 ? start.offset : 0, i === all.length - 1 ? end.offset : undefined),
    }));
    event.preventDefault();
    event.clipboardData!.setData("text/plain", lines.map((l) => l.text).join("\n"));
    event.clipboardData!.setData(CLIPBOARD, JSON.stringify(lines));
    if (event.type !== "cut") return;
    caretBefore = range;
    const { blocks, caret } = replaced(scene, range, "");
    apply(scene, blocks, caret);
  }
  document.addEventListener("copy", copy);
  document.addEventListener("cut", copy);

  document.addEventListener("paste", (event) => {
    const scene = sceneOf(event.target as Node);
    const range = scene && selected(scene);
    if (!scene || !range) return;
    event.preventDefault();
    const own = event.clipboardData!.getData(CLIPBOARD);
    const text = event.clipboardData!.getData("text/plain").replace(/\r\n?/g, "\n");
    const lines: Block[] = own
      ? JSON.parse(own)
      : parseScene(text, { pasted: true }).blocks.map(({ type, text }) => ({ type, text }));
    if (!lines.length) return;
    caretBefore = range;
    const oneLine = lines.length === 1 ? (own ? lines[0].text : text.replace(/\n/g, "")) : null;
    const { blocks, caret } = replaced(scene, range, oneLine ?? lines);
    apply(scene, blocks, caret);
  });

  /* ── Saving ──────────────────────────────────────────────────────────── */

  const textOf = (scene: Scene) => serialiseScene({ blocks: scene.blocks, tail: scene.tail });
  const unsaved = (scene: Scene) => textOf(scene) !== scene.saved;

  function saveSoon(scene: Scene, delay = SAVE_DELAY): void {
    clearTimeout(scene.timer);
    scene.timer = window.setTimeout(() => save(scene), delay);
    showStatus();
  }

  async function save(scene: Scene): Promise<void> {
    clearTimeout(scene.timer);
    scene.timer = undefined;
    if (scene.saving || scene.conflict) return;
    const body = textOf(scene);
    if (body === scene.saved) {
      scene.error = undefined;
      return showStatus();
    }
    scene.saving = true;
    showStatus();
    try {
      const response = await fetch("/api/scenes/save", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ id: scene.id, version: scene.version, body }),
      });
      const result = await response.json();
      scene.error = undefined;
      if (response.ok) {
        scene.version = result.version;
        scene.saved = body;
      } else if (response.status === 409) {
        scene.conflict = result.current;
        conflictNote(scene).hidden = false;
      } else {
        scene.error = `Not saved: ${result.error}`;
      }
    } catch {
      scene.error = "Not saved: wReady isn't answering. Keep this page open; it keeps trying.";
    }
    scene.saving = false;
    if (scene.error) saveSoon(scene, RETRY_DELAY);
    else if (unsaved(scene) && !scene.conflict) saveSoon(scene);
    showStatus();
  }

  const conflictNote = (scene: Scene) =>
    scene.el.parentElement!.querySelector<HTMLElement>(".conflict")!;

  document.addEventListener("click", (event) => {
    const button = (event.target as Element).closest<HTMLButtonElement>("[data-keep]");
    const scene = button && scenes.find((s) => conflictNote(s).contains(button));
    if (!button || !scene?.conflict) return;
    const { version, body } = scene.conflict;
    scene.conflict = undefined;
    scene.version = version;
    scene.saved = body;
    conflictNote(scene).hidden = true;
    if (button.dataset.keep === "mine") {
      save(scene);
      return;
    }
    const other = parseScene(body);
    scene.tail = other.tail;
    caretBefore = null;
    apply(scene, other.blocks, { line: 0, offset: 0 });
  });

  window.addEventListener("beforeunload", (event) => {
    if (scenes.some(unsaved)) event.preventDefault();
  });
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) scenes.filter((s) => s.timer).forEach(save);
  });

  /* ── The bar and the scene list ──────────────────────────────────────── */

  function showStatus(): void {
    const error = scenes.find((s) => s.error)?.error;
    const conflict = scenes.find((s) => s.conflict);
    const busy = scenes.some((s) => s.saving || s.timer);
    status.textContent = error ?? (conflict ? "Not saved: see the note in the script" : busy ? "Saving…" : "Saved");
    status.dataset.state = error || conflict ? "problem" : busy ? "busy" : "saved";
  }

  function showPages(): void {
    const pages = Math.max(1, Math.round(scenes.reduce((sum, s) => sum + s.pages, 0)));
    byId("pages").textContent = `about ${pages} ${pages === 1 ? "page" : "pages"}`;
  }

  let shownScene = "";
  document.addEventListener("selectionchange", () => {
    const scene = sceneOf(getSelection()?.anchorNode ?? null);
    const range = scene && selected(scene);
    if (!scene || !range) return;
    const type = scene.blocks[range.start.line]?.type;
    typeButtons.forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.type === type)));
    if (scene.id === shownScene) return;
    document.querySelector(".scenes [aria-current]")?.removeAttribute("aria-current");
    const link = document.querySelector(`[data-link="${scene.id}"]`);
    link?.setAttribute("aria-current", "true");
    link?.scrollIntoView({ block: "nearest" });
    shownScene = scene.id;
  });

  typeButtons.forEach((button) => {
    button.addEventListener("mousedown", (event) => event.preventDefault()); // keeps the cursor in the script
    button.addEventListener("click", () => {
      const scene = sceneOf(getSelection()?.anchorNode ?? null);
      const range = scene && selected(scene);
      if (!scene || !range) return;
      caretBefore = range;
      setType(scene, range, button.dataset.type as BlockType);
    });
  });

  byId("print").addEventListener("click", () => window.print());
  showPages();
  showStatus();
  document.documentElement.dataset.ready = "true";
}
