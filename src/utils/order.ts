/**
 * The places of scenes and episodes, and what to call them.
 *
 * A scene or an episode without a number is written already but has no place in the script
 * yet. File names say nothing about the order: they stay the same when something moves.
 */
import { getEntry, type CollectionEntry } from "astro:content";

type Scene = Pick<CollectionEntry<"scenes">, "data">;
type Episode = Pick<CollectionEntry<"episodes">, "data">;

/** After everything that has a number. */
const LAST = 1_000_000;
const sceneRank = ({ data }: Scene) => data.sceneNumber ?? LAST + (data.unplaced ?? 0);

export const byScene = (a: Scene, b: Scene) => sceneRank(a) - sceneRank(b);
export const byEpisode = (a: Episode, b: Episode) =>
  (a.data.episodeNumber ?? LAST) - (b.data.episodeNumber ?? LAST) || a.data.title.localeCompare(b.data.title);

export const sceneName = ({ data }: Scene) => (data.sceneNumber ? `Scene ${data.sceneNumber}` : "Unplaced");
/** `Episode 3`, or the title when it has no place yet. */
export const episodeName = ({ data }: Episode) =>
  data.episodeNumber ? `Episode ${data.episodeNumber}` : data.title;

/** What the scene lists say and filter by. */
export async function episodeOf({ data }: Scene): Promise<string | undefined> {
  const episode = data.episode && (await getEntry(data.episode));
  if (episode) return episodeName(episode);
  return data.unplaced ? "Unplaced" : undefined;
}

/** The numbers of the scene a beat is in and of its episode, as far as they have one. */
export async function placeOf(scene?: string | { id: string }): Promise<{ episode?: number; scene?: number }> {
  const id = typeof scene === "string" ? scene : scene?.id;
  const entry = id ? await getEntry("scenes", id) : undefined;
  const episode = entry?.data.episode && (await getEntry(entry.data.episode));
  return { episode: episode?.data.episodeNumber, scene: entry?.data.sceneNumber };
}
