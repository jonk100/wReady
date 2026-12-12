import {
  defineCollection,
  reference,
  glob,
  z,
  nonEmptyString,
  positiveInt
} from "./utils";

export const poems = defineCollection({
  loader: glob({ pattern: "**/*.{md,mdx}", base: "./src/content/poems" }),
  schema: z.object({
    title: z.string(),
    set: reference("sets").optional(),
    form: z.string().optional(),
    themes: z.array(reference("themes")).default([]),
    status: z.enum(["draft", "revised", "complete"]).default("draft"),
    writtenAt: z.coerce.date().optional(),
  }),
});