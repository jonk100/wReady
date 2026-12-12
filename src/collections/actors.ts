import {
  defineCollection,
  reference,
  glob,
  z,
  nonEmptyString,
  positiveInt,
  type SchemaContext
} from "./utils";

/**
 * `actors` — people who appear in reviewed films and TV series.
 *
 * Created automatically by enrich-actors.ts from cast data written
 * by enrich-tmdb.ts. Reviews reference actor slugs via their `cast` field.
 *
 * Slug convention: "{actor-name}" e.g. "elliott-gould"
 * Example file:   src/content/actors/elliott-gould.mdx
 */
export const actors = defineCollection({
  loader: glob({ pattern: "**/*.{md,mdx}", base: "./src/content/actors" }),
  schema: ({ image }: SchemaContext) =>
    z.object({
      /** Full name as it appears in TMDB */
      name: z.string(),

      /** TMDB person ID — used for API lookups and deduplication */
      tmdbId: z.number().int().positive(),

      /** Date of birth in ISO format e.g. "1938-08-29" */
      born: z.string().nullable().optional(),

      /** Place of birth e.g. "New York City, New York, USA" */
      from: z.string().nullable().optional(),

      /**
       * Local path to the downloaded TMDB profile image.
       * Populated by enrich-actors.ts.
       * Uses Astro's image() helper for optimisation.
       */
      heroImage: z.string().startsWith("/images/").nullable().optional(),
    }),
});