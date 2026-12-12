import {
  defineCollection,
  reference,
  glob,
  z,
  nonEmptyString,
  positiveInt
} from "./utils";

export const chapters = defineCollection({
  loader: glob({ pattern: "**/*.{md,mdx}", base: "./src/content/chapters" }),
  schema: z.object({
    title: z.string().optional(),
    project: reference("projects"),
    book: reference("books"),
    chapterNumber: z.number().int().positive(),
    characters: z.array(reference("characters")).default([]),
    locations: z.array(reference("locations")).default([]),
    plots: z.array(reference("plots")).default([]),
    themes: z.array(reference("themes")).default([]),
    synopsis: z.string().optional(),
    status: z
      .enum(["outline", "first-draft", "revised", "locked"])
      .default("outline"),
  }),
});