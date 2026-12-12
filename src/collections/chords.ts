import {
  defineCollection,
  reference,
  glob,
  z,
  nonEmptyString,
  positiveInt
} from "./utils";

/**
 * `chords` — a reference library of specific chord voicings with
 * guitar fingering data.
 *
 * Each record is a specific voicing, not just a chord name.
 * Slug convention: "{chord-name}-{root-string-number}"
 *
 * The number suffix encodes the root note's string position:
 *   0 = open voicing (no barre)
 *   1 = root on string 1 / low E (E-shape barre)
 *   2 = root on string 2 / A string (A-shape barre)
 *   3 = root on string 3 / D string (D-shape barre)
 *
 * Example slugs: "am7-0", "am7-1", "am7-2"
 * Example file:  src/content/chords/am7-1.mdx
 */
export const chords = defineCollection({
  loader: glob({ pattern: "**/*.{md,mdx}", base: "./src/content/chords" }),
  schema: z.object({
    displayName: z.string(),
    voicingLabel: z.string(),
    // z.coerce ensures strings like "-1" become numbers
    baseFret: z.coerce.number().default(1),
    fingering: z.array(z.coerce.number()),
    frets: z.array(z.coerce.number()),
    
    // Barre must have exactly 2 string indices (start and end)
    barre: z.object({
      finger: z.coerce.number(),
      fret: z.coerce.number(),
      strings: z.tuple([z.coerce.number(), z.coerce.number()]),
    }).optional(),

    notes: z.array(z.coerce.string()).optional(), // Coerce to string to handle unquoted YAML
    alternateNames: z.array(z.string()).optional(),
    enharmonic: z.string().optional(),
  }),
});