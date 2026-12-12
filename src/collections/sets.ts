import {
  defineCollection,
  reference,
  glob,
  z,
  nonEmptyString,
  positiveInt
} from "./utils";

export const sets = defineCollection({
  loader: glob({ pattern: "**/*.{md,mdx}", base: "./src/content/sets" }),
  schema: z.object({
    title: z.string(),
    contentTypes: z.array(z.enum(["poems", "short-stories", "dreams"])).default([]),
    themes: z.array(reference("themes")).default([]),
    status: z.enum(["draft", "complete", "published"]).default("draft"),
  }),
});