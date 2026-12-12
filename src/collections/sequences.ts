import {
  defineCollection,
  reference,
  glob,
  z,
  nonEmptyString,
  positiveInt
} from "./utils";

export const sequences = defineCollection({
  loader: glob({ pattern: "**/*.{md,mdx}", base: "./src/content/sequences" }),
  schema: z.object({
    title: z.string(),
    project: reference("projects"),
    episode: reference("episodes").optional(),
    sequenceNumber: z.number().int().positive(),
    description: z.string().optional(),
  }),
});