import {
  defineCollection,
  reference,
  glob,
  z,
  nonEmptyString,
  positiveInt
} from "./utils";

export const songs = defineCollection({
  loader: glob({ pattern: "**/*.{md,mdx}", base: "./src/content/songs" }),
  schema: z.object({
    title: z.string(),

    /** Optional album this song belongs to */
    album: reference("albums").optional(),

    /** Key root e.g. "G", "C#", "Bb" */
    keyRoot: z.string(),

    /** Key mode */
    keyMode: z.enum(["major", "minor"]),

    /** Tempo in BPM */
    tempo: z.number().int().positive().optional(),

    /** Time signature numerator e.g. 4 for 4/4 */
    timeSignatureTop: z.number().int().positive().default(4),

    /** Time signature denominator e.g. 4 for 4/4 */
    timeSignatureBottom: z.number().int().positive().default(4),

    /**
     * Specific chord voicings used in this song, by slug.
     * e.g. ["g-0", "d-0", "em-0", "b-1", "c-0", "a-0"]
     * Drives the hover chord diagram feature — display name
     * comes from the chord record's `displayName` field.
     */
    chordVoicings: z.array(reference("chords")).default([]),

    /**
     * Ordered playback sequence of section names.
     * e.g. ["verse", "chorus", "solo", "verse", "bridge", "verse", "chorus", "solo"]
     * Names must match the `name` fields in `sections` below.
     */
    structure: z.array(z.string()).default([]),

    /**
     * Unique section definitions — each section type appears once here
     * regardless of how many times it appears in `structure`.
     * Each entry has:
     *   - name:    matches entries in `structure` e.g. "verse"
     *   - chords:  chord display names per bar e.g. ["G", "D", "Em", "B"]
     *   - bars:    total bar count for the section
     *   - repeats: how many times the section repeats when it appears
     */
    sections: z
      .array(
        z.object({
          name: z.string(),
          chords: z.array(z.string()),
          repeats: z.number().int().positive().default(1),
          bars: z.number().int().positive(),
        })
      )
      .default([]),

    themes: z.array(reference("themes")).default([]),
    chordSheetUrl: z.string().url().optional(),
    status: z
      .enum(["idea", "demo", "arranged", "recorded", "released"])
      .default("idea"),
    writtenAt: z.coerce.date().optional(),
  }),
});