import {
  defineCollection,
  reference,
  glob,
  z,
  nonEmptyString,
  positiveInt
} from "./utils";

export const locations = defineCollection({
  loader: glob({ pattern: "**/*.{md,mdx}", base: "./src/content/locations" }),
  schema: z.object({
    name: z.string(),
    project: reference("projects"),
    intOrExt: z.enum(["INT", "EXT", "INT/EXT"]).optional(),
    realWorldRef: z.string().optional(),
    type: z.enum(["interior", "exterior", "misc"]).optional(),
    description: z.string().optional(),
    mood: z.string().optional(),
    visual_notes: z.string().optional(),
    practical_notes: z.string().optional(),
    scenes_used: z.array(reference("scenes")).default([]),
    reference_images: z.array(z.string()).default([]),
    created: z.date().optional(),
  }),
});