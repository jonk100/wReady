/**
 * POST /api/scenes/save  { id, version, body }  or  { id, version, raw }
 *
 * Saves one scene file. Works only while the app runs on this computer
 * (`pnpm dev`), and only for pages the app itself serves.
 */
import type { APIRoute } from "astro";
import { readVersion, saveScene, SceneChangedError } from "@/utils/script/sceneFiles";

export const prerender = false;

const json = (status: number, data: object) =>
  new Response(JSON.stringify(data), { status, headers: { "Content-Type": "application/json" } });

export const POST: APIRoute = async ({ request }) => {
  if (!import.meta.env.DEV) return json(403, { error: "Saving works only on your own computer." });

  const origin = request.headers.get("origin");
  const isJson = request.headers.get("content-type")?.startsWith("application/json");
  if (!isJson || !origin || new URL(origin).host !== request.headers.get("host")) {
    return json(403, { error: "Only wReady's own pages can save." });
  }

  const { id, version, body, raw } = await request.json().catch(() => ({}));
  const hasText = typeof body === "string" || typeof raw === "string";
  if (typeof id !== "string" || typeof version !== "string" || !hasText) {
    return json(400, { error: "The save request was incomplete." });
  }

  try {
    return json(200, await saveScene({ id, version, body, raw }));
  } catch (error) {
    if (error instanceof SceneChangedError) {
      return json(409, { error: error.message, current: await readVersion(id) });
    }
    return json(500, { error: error instanceof Error ? error.message : String(error) });
  }
};
