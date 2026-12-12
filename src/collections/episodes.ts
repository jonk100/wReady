import {
  defineCollection,
  reference,
  glob,
  z,
  nonEmptyString,
  positiveInt
} from "./utils";

export const episodes = defineCollection({
  loader: glob({ pattern: "**/*.{md,mdx}", base: "./src/content/episodes" }),
  schema: z.object({
    title: z.string(),
    project: reference("projects"),
    episodeNumber: z.number().int().positive(),
    logline: z.string().optional(),
    status: z
      .enum(["outline", "first-draft", "revised", "locked"])
      .default("outline"),
    themes: z.array(reference("themes")).default([]),

    /**
     * Episode-level plot prioritization.
     * These fields allow episodes to declare which plots are dominant,
     * active, or anchoring tension without hardcoding A/B/C enums.
     * All fields reference actual plot entries for flexibility.
     */
    /** Which plot provides the primary agency and visible tension this episode */
    dominantDriver: reference("plots").optional(),
    
    /** Which plots have scenes/progression this episode (3–4 recommended) */
    activePlots: z.array(reference("plots")).default([]),
    
    /** Which plot's emotional stakes will peak this episode */
    tensionAnchor: reference("plots").optional(),
  }),
});