import {
  defineCollection,
  reference,
  glob,
  z,
  nonEmptyString,
  positiveInt
} from "./utils";

export const beats = defineCollection({
  loader: glob({ pattern: "**/*.{md,mdx}", base: "./src/content/beats" }),
  schema: z.object({
    project: reference("projects"),

    scene: reference("scenes").optional(),
    chapter: reference("chapters").optional(),

    /** What character is trying to achieve in THIS beat */
    objective: z.string().optional(),

    /** The tactic used (verb-driven: persuade, deflect, threaten) */
    action: z.string().optional(),

    /** What changes as a result */
    outcome: z.string().optional(),

    /** Who is driving this beat (character forcing change) */
    owner: z.array(reference("characters")).default([]),

    /** One-line dramatic summary */
    summary: z.string(),

    /** Plot-specific connections */
    plots: z.array(z.object({
      plot: reference("plots"),
      tension: z.number().int().min(1).max(10),
      beatType: z.enum([
        "setup",
        "turn",
        "payoff",
        "revelation",
        "decision",
        "advancement",
        "escalation",
        "evolution"
      ]),
      beatNumber: z.number().int().positive().optional(),
    })),

    /** Optional global classification */
    beatType: z.enum([
      "setup",
      "turn",
      "payoff",
      "revelation",
      "decision",
      "advancement",
      "escalation",
      "evolution"
    ]).optional(),

    tension: z.number().int().min(1).max(10).optional(),

    themes: z.array(reference("themes")).default([]),
  }),
});