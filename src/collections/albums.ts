import {
  defineCollection,
  reference,
  glob,
  z,
  nonEmptyString,
  positiveInt
} from "./utils";

export const albums = defineCollection({
  loader: glob({ pattern: "**/*.{md,mdx}", base: "./src/content/albums" }),
  schema: z.object({
    title: z.string(),
    year: z.number().int().optional(),
    keyRoot: z.string().optional(),
    keyMode: z.enum(["major", "minor"]).optional(),
    themes: z.array(reference("themes")).default([]),
    status: z
      .enum(["demo", "recording", "mixing", "mastered", "released"])
      .default("demo"),
  }),
});