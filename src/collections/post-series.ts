import {
  defineCollection,
  reference,
  glob,
  z,
  nonEmptyString,
  positiveInt
} from "./utils";

export const postSeries = defineCollection({
  loader: glob({ pattern: "**/*.{md,mdx}", base: "./src/content/post-series" }),
  schema: z.object({
    title: z.string(),
    description: z.string().optional(),
    /**
     * Controls how posts in this series are sorted in listings.
     * - "date"     → chronological (reviews, essays)
     * - "position" → manual ordering (course modules, structured series)
     */
    sortBy: z.enum(["date", "position"]).default("date"),
  }),
});