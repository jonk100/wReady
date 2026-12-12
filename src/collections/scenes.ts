import {
  defineCollection,
  reference,
  glob,
  z,
  nonEmptyString,
  positiveInt
} from "./utils";

export const scenes = defineCollection({
  loader: glob({ pattern: "**/*.{md,mdx}", base: "./src/content/scenes" }),
  schema: z.object({
    title: z.string().default("Untitled"),
    heading: z.string(),
    project: reference("projects"),
    episode: reference("episodes").optional(),
    sequence: reference("sequences").optional(),
    sceneNumber: z.number().int().positive(),
    intOrExt: z.enum(["INT", "EXT", "INT/EXT"]),
    location: z.array(reference("locations")).default([]),
    timeOfDay: z
      .enum(["DAY", "NIGHT", "DAWN", "DUSK", "CONTINUOUS", "LATER", "MOMENTS LATER"])
      .default("DAY"),
    characters: z.array(reference("characters")).default([]),
    plots: z.array(reference("plots")).default([]),
    themes: z.array(reference("themes")).default([]),
    synopsis: z.string().optional(),
    pageCount: z.number().positive().optional(),
    status: z
      .enum(["outline", "first-draft", "revised", "locked"])
      .default("outline"),
  }),
});