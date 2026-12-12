import {
  defineCollection,
  reference,
  glob,
  z,
  nonEmptyString,
  positiveInt
} from "./utils";

export const shortStories = defineCollection({
  loader: glob({ pattern: "**/*.{md,mdx}", base: "./src/content/short-stories" }),
  schema: z.object({
    title: z.string(),
    set: reference("sets").optional(),
    companionProject: reference("projects").optional(),
    wordCount: z.number().int().positive().optional(),
    themes: z.array(reference("themes")).default([]),
    status: z.enum(["draft", "revised", "complete"]).default("draft"),
    writtenAt: z.coerce.date().optional(),
  }),
});