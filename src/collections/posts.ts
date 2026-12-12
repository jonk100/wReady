import {
  defineCollection,
  reference,
  glob,
  z,
  nonEmptyString,
  positiveInt
} from "./utils";

export const posts = defineCollection({
  loader: glob({ pattern: "**/*.{md,mdx}", base: "./src/content/posts" }),
  schema: z.object({
    title: z.string(),
    postSeries: reference("post-series"),
    position: z.number().int().positive().optional(),
    excerpt: z.string().optional(),
    publishedAt: z.coerce.date().optional(),
    updatedAt: z.coerce.date().optional(),
    tags: z.array(z.string()).default([]),
    themes: z.array(reference("themes")).default([]),
    status: z.enum(["draft", "published"]).default("draft"),
  }),
});