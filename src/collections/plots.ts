import {
  defineCollection,
  reference,
  glob,
  z,
  nonEmptyString,
  positiveInt
} from "./utils";

export const plots = defineCollection({
  loader: glob({ pattern: "**/*.{md,mdx}", base: "./src/content/plots" }),
  schema: z.object({
    title: z.string(),
    project: reference("projects"),
    plotType: z.enum(["main", "sub"]).default("main"),
    plotLevel: z.enum(["A", "B", "C", "D"]).default("A"),
    parentPlot: reference("plots").optional(),
    summary: z.string().optional(),
    themes: z.array(reference("themes")).default([]),
  }),
});