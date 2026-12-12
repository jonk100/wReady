import {
  defineCollection,
  reference,
  glob,
  z,
  nonEmptyString,
  positiveInt
} from "./utils";

export const books = defineCollection({
  loader: glob({ pattern: "**/*.{md,mdx}", base: "./src/content/books" }),
  schema: z.object({
    title: z.string(),
    project: reference("projects"),
    genres: z.array(z.string()).default([]),
    themes: z.array(reference("themes")).default([]),
    status: z
      .enum(["outline", "drafting", "first-draft", "revised", "complete"])
      .default("outline"),
  }),
});