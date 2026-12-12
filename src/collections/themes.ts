import {
  defineCollection,
  reference,
  glob,
  z,
  nonEmptyString,
  positiveInt
} from "./utils";

export const themes = defineCollection({
  loader: glob({ pattern: "**/*.{md,mdx}", base: "./src/content/themes" }),
  schema: z.object({
    title: z.string(),
    description: z.string().optional(),
  }),
});