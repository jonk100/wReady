import {
  defineCollection,
  reference,
  glob,
  z,
  nonEmptyString,
  positiveInt,
  themesField
} from "./utils";

export const projects = defineCollection({
  loader: glob({ pattern: "**/*.{md,mdx}", base: "./src/content/projects" }),
  schema: z.object({
    title: z.string(),
    type: z.enum(["screenplay-series", "standalone-film", "book"]),
    logline: z.string().optional(),
    synopsis: z.string().optional(),
    genres: z.array(z.string()).default([]),
    themes: themesField(),
    status: z
      .enum(["development", "in-progress", "first-draft", "revised", "complete"])
      .default("development"),
    episodeCount: z.number().int().positive().optional(),
    startedAt: z.coerce.date().optional(),
    updatedAt: z.coerce.date().optional(),
  }),
});