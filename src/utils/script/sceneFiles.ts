/**
 * Reads and saves scene files on disk. Only for the app running on your own
 * computer (`pnpm dev`): the published site has no scene files to change.
 */
import { createHash } from "node:crypto";
import fs from "node:fs/promises";
import path from "node:path";
import matter from "gray-matter";
import { splitFile, syncHeading } from "./blocks.ts";

export interface SceneFile {
  id: string;
  title: string;
  number: number;
  /** Whether it has a place in the script, or only in its episode or among the unplaced. */
  placed: boolean;
  episode: string;
  body: string;
  version: string;
}

export class SceneChangedError extends Error {}

const defaultRoot = () => process.cwd();
const scenesDir = (root: string, project: string) => path.join(root, "src/content/scripts", project, "scenes");
const versionOf = (raw: string) => createHash("sha256").update(raw).digest("hex").slice(0, 16);

/** `project/episode-1/s1-name` and nothing that could lead out of the folder. */
const ID = /^[a-z0-9_-]+(\/[a-z0-9_-]+)+$/i;

export function fileFor(id: string, root = defaultRoot()): string {
  if (!ID.test(id)) throw new Error("That is not a scene name.");
  const [project, ...rest] = id.split("/");
  return `${path.join(scenesDir(root, project), ...rest)}.mdx`;
}

export async function listScenes(project: string, root = defaultRoot()): Promise<SceneFile[]> {
  if (!/^[a-z0-9_-]+$/i.test(project)) return [];
  const dir = scenesDir(root, project);
  const names = await fs.readdir(dir, { recursive: true }).catch(() => [] as string[]);
  const scenes = await Promise.all(
    names.filter((name) => name.endsWith(".mdx")).map(async (name) => {
      const raw = await fs.readFile(path.join(dir, name), "utf8");
      const { data } = matter(raw);
      return {
        id: `${project}/${name.replace(/\.mdx$/, "").split(path.sep).join("/")}`,
        title: String(data.title ?? "Untitled"),
        number: Number(data.sceneNumber ?? data.unplaced ?? 0),
        placed: data.unplaced === undefined,
        episode: String(data.episode ?? "").split("/").pop() ?? "",
        body: splitFile(raw).body,
        version: versionOf(raw),
      };
    }),
  );
  return scenes.sort((a, b) => Number(b.placed) - Number(a.placed) || a.number - b.number || a.id.localeCompare(b.id));
}

/**
 * Saves a scene's text (`body`) or its whole file (`raw`).
 *
 * `version` is the version the editor started from. If the file has changed
 * since, nothing is saved and SceneChangedError is thrown.
 * The first save of a day keeps the scene as it was in `.backups/`.
 */
export async function saveScene(
  { id, version, body, raw }: { id: string; version: string; body?: string; raw?: string },
  root = defaultRoot(),
): Promise<{ version: string }> {
  const file = fileFor(id, root);
  const current = await fs.readFile(file, "utf8");
  if (versionOf(current) !== version) throw new SceneChangedError("The scene changed outside the editor.");

  const old = splitFile(current);
  const next = raw ?? syncHeading(old.frontmatter, old.body, body ?? "") + (body ?? "");
  if (next === current) return { version };
  if (raw !== undefined) matter(raw); // throws when the frontmatter can't be read

  const today = new Date().toLocaleDateString("sv-SE");
  const backup = path.join(root, ".backups/scenes", today, `${id}.mdx`);
  await fs.mkdir(path.dirname(backup), { recursive: true });
  await fs.writeFile(backup, current, { flag: "wx" }).catch((error) => {
    if (error.code !== "EEXIST") throw error;
  });

  await fs.writeFile(file, next);
  return { version: versionOf(next) };
}

export async function readVersion(id: string, root = defaultRoot()): Promise<{ version: string; body: string }> {
  const raw = await fs.readFile(fileFor(id, root), "utf8");
  return { version: versionOf(raw), body: splitFile(raw).body };
}
