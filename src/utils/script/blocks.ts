/**
 * Turns the text of a scene file into screenplay blocks and back.
 *
 * Lines nobody touched are written back exactly as they were, so editing one
 * line of a scene changes only that line in the file. The rules for lines
 * without a code (`a-`, `c-`…) match src/plugins/remark-screenplay.ts.
 */

export type BlockType =
  | "scene"
  | "action"
  | "character"
  | "parenthetical"
  | "dialogue"
  | "transition"
  | "act-break";

export interface Block {
  type: BlockType;
  text: string;
  /** Blank lines above it in the file. */
  gap?: number;
  /** The line as it was in the file, and what it was read as. */
  source?: { line: string; type: BlockType; text: string };
}

export interface SceneText {
  blocks: Block[];
  /** Whatever follows the last block: usually one newline. */
  tail: string;
}

const CODES: Record<BlockType, string> = {
  scene: "s-",
  action: "a-",
  character: "c-",
  parenthetical: "p-",
  dialogue: "d-",
  transition: "t-",
  "act-break": "ab-",
};

const TYPES: Record<string, BlockType> = {
  s: "scene", scene: "scene",
  a: "action", action: "action",
  c: "character", character: "character",
  p: "parenthetical", parenthetical: "parenthetical",
  d: "dialogue", dialogue: "dialogue",
  t: "transition", transition: "transition",
  ab: "act-break", "act-break": "act-break",
};

const CODED_LINE =
  /^(scene|action|character|dialogue|parenthetical|transition|act-break|ab|s|a|c|d|p|t)-\s*(.+)$/i;

export const SCENE_HEADING = /^(int\.?\/ext\.?|int|ext)\b/i;
const CHARACTER_NAME = /^(?=.*[A-Z])[A-Z0-9 .,'()\-/&]+$/;

/** Parentheticals always carry their brackets in the editor. */
export function withBrackets(text: string): string {
  const inner = text.trim().replace(/^\(/, "").replace(/\)$/, "").trim();
  return inner ? `(${inner})` : "";
}

/** `<` and `{` mean code in MDX, so they are written with a backslash. */
const escapeMdx = (text: string) => text.replace(/[<{]/g, "\\$&");
const unescapeMdx = (text: string) => text.replace(/\\([<{])/g, "$1");

function readLine(line: string, inDialogue: boolean): { type: BlockType; text: string } {
  const raw = line.trim();
  const coded = raw.match(CODED_LINE);
  let type: BlockType;
  if (coded) type = TYPES[coded[1].toLowerCase()];
  else if (SCENE_HEADING.test(raw)) type = "scene";
  else if (CHARACTER_NAME.test(raw)) type = "character";
  else if (inDialogue) type = /^\(.*\)$/.test(raw) ? "parenthetical" : "dialogue";
  else type = "action";

  const text = unescapeMdx(coded ? coded[2].trim() : raw);
  return { type, text: type === "parenthetical" ? withBrackets(text) : text };
}

/**
 * `pasted` text comes from other programs, where a blank line ends a speech.
 * In scene files a speech carries on over blank lines.
 */
export function parseScene(body: string, { pasted = false } = {}): SceneText {
  const blocks: Block[] = [];
  let gap = 0;
  let inDialogue = false;
  const lines = body.split("\n");
  let used = 0;

  lines.forEach((line, index) => {
    if (!line.trim()) {
      gap++;
      if (pasted) inDialogue = false;
      return;
    }
    const { type, text } = readLine(line, inDialogue);
    inDialogue = ["character", "parenthetical", "dialogue"].includes(type);
    blocks.push({ type, text, gap, source: { line, type, text } });
    gap = 0;
    used = index + 1;
  });

  const rest = lines.slice(used);
  return { blocks, tail: blocks.length ? rest.map((l) => "\n" + l).join("") : body };
}

export function serialiseScene({ blocks, tail }: SceneText): string {
  let out = "";
  for (const block of blocks) {
    const text = block.text.replace(/\s+/g, " ").trim();
    const { source } = block;
    const untouched = source && source.type === block.type && source.text === block.text;
    if (!text && !untouched) continue;

    const attached = block.type === "dialogue" || block.type === "parenthetical";
    const gap = block.gap ?? (attached ? 0 : 1);
    if (out) out += "\n".repeat(gap + 1);
    else out += "\n".repeat(block.gap ?? 1);

    if (untouched) out += source.line;
    else {
      const shown = block.type === "parenthetical" ? withBrackets(text)
        : block.type === "character" || block.type === "scene" ? text.toUpperCase()
        : text;
      out += CODES[block.type] + escapeMdx(shown);
    }
  }
  return out + tail;
}

/** Splits a scene file into its frontmatter (kept as it is) and its text. */
export function splitFile(raw: string): { frontmatter: string; body: string } {
  const match = raw.match(/^---\n[\s\S]*?\n---[ \t]*(?:\n|$)/);
  const frontmatter = match?.[0] ?? "";
  return { frontmatter, body: raw.slice(frontmatter.length) };
}

const firstHeading = (body: string) =>
  parseScene(body).blocks.find((b) => b.type === "scene")?.text;

/**
 * When a scene's first heading changes, the frontmatter that repeats it
 * (`heading`, `intOrExt`, `timeOfDay`) follows. A `heading` that was already
 * different on purpose is left alone.
 */
export function syncHeading(frontmatter: string, oldBody: string, newBody: string): string {
  const before = firstHeading(oldBody);
  const after = firstHeading(newBody);
  if (!before || !after || before === after) return frontmatter;

  const set = (fm: string, key: string, value: string) =>
    fm.replace(new RegExp(`^${key}:.*$`, "m"), () => `${key}: ${JSON.stringify(value)}`);
  const current = frontmatter.match(/^heading:\s*(.*)$/m)?.[1].trim().replace(/^(["'])(.*)\1$/, "$2");
  if (current?.toUpperCase() !== before.toUpperCase()) return frontmatter;

  let result = set(frontmatter, "heading", after);
  const place = after.match(/^(int\.?\/ext|int|ext)/i)?.[1].toUpperCase().replace(".", "");
  if (place) result = set(result, "intOrExt", place);
  const time = after.match(/[-–—]\s*(MOMENTS LATER|DAY|NIGHT|DAWN|DUSK|CONTINUOUS|LATER)\b/i)?.[1];
  if (time) result = set(result, "timeOfDay", time.toUpperCase());
  return result;
}

/** How many characters fit on a line, for the page estimate. */
const WIDTHS: Record<BlockType, number> = {
  scene: 60, action: 60, character: 38, parenthetical: 25,
  dialogue: 35, transition: 60, "act-break": 60,
};

/** Printed pages, roughly: 52 lines of 12-point Courier to a page. */
export function estimatePages(blocks: Block[]): number {
  let lines = 0;
  for (const { type, text } of blocks) {
    if (!text.trim()) continue;
    lines += Math.ceil(text.length / WIDTHS[type]);
    if (type !== "dialogue" && type !== "parenthetical") lines += 1;
  }
  return lines / 52;
}
