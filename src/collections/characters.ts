import {
  defineCollection,
  reference,
  glob,
  z,
  nonEmptyString,
  positiveInt
} from "./utils";

export const characters = defineCollection({
  loader: glob({ pattern: "**/*.{md,mdx}", base: "./src/content/characters" }),
  schema: z.object({
    name: z.string(),
    project: reference("projects"),
    role: z.string().optional(),
    arc: z.string().optional(),
    themes: z.array(reference("themes")).default([]),
    dialogue_name: z.union([z.string(), z.array(z.string())]).optional(),
    character_type: z.enum(["historical_figure", "fictional", "composite"]).optional(),
    age: z.object({
      act_1: z.number().optional(),
      act_2: z.number().optional(),
      act_3: z.number().optional(),
    }).optional(),
    occupation: z.string().optional(),
    description: z.string().optional(),
    first_appearance: reference("scenes").optional(),
    last_appearance: reference("scenes").optional(),
    created: z.date().optional(),
    updated: z.date().optional(),
  }),
});