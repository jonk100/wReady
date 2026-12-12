import {
  defineCollection,
  reference,
  glob,
  z,
  nonEmptyString,
  positiveInt,
  optionalString,
  type SchemaContext
} from "./utils";

/**
 * `reviews` — film, TV, and other media reviews.
 *
 * TMDB fields are populated automatically by enrich-tmdb.ts.
 * The `cast` field is populated by enrich-actors.ts after actor
 * files have been created in src/content/actors/.
 *
 * Enrichment workflow:
 *   1. Create stub review with `category`, `title`, `pubDate`
 *   2. pnpm run enrich:tmdb   → writes tmdbId, poster, year, overview, castDetailed
 *   3. pnpm run enrich:actors → creates actor files, writes cast slugs, removes castDetailed
 */
export const reviews = defineCollection({
  loader: glob({ pattern: "**/*.{md,mdx}", base: "./src/content/reviews" }),
  schema: ({ image }: SchemaContext) =>
    z
      .object({
        // --- Core identity ---
        title: nonEmptyString,
        subtitle: optionalString,
        postSeries: reference("post-series").optional(),
        category: z.enum(["book", "movie", "album", "game", "restaurant", "product", "tv"]),
        pubDate: z.coerce.date(),
        status: z.enum(["draft", "published"]).default("draft"),

        // --- Taxonomy ---
        tags: z.array(z.string()).default([]),
        themes: z.array(reference("themes")).default([]),
        heroImage: image().optional(),

        // --- TV specifics ---
        season: positiveInt.optional(),
        episode: positiveInt.optional(),
        episodes: positiveInt.optional(),

        // --- External ratings ---
        url: z.string().url().optional(),
        imdbId: optionalString,
        imdbRating: z.number().min(0).max(10).optional(),
        tmdbRating: z.number().min(0).max(100).optional(),
        rottenTomatoesId: optionalString,
        rottenTomatoesRating: z.number().min(0).max(100).optional(),

        // --- Category scores (1-10 scale) ---
        writingScore: z.number().min(1).max(10).optional(),
        cohesionScore: z.number().min(1).max(10).optional(),
        performancesScore: z.number().min(1).max(10).optional(),
        pacingScore: z.number().min(1).max(10).optional(),
        productionScore: z.number().min(1).max(10).optional(),
        cinematographyScore: z.number().min(1).max(10).optional(),
        soundScore: z.number().min(1).max(10).optional(),

        // --- Final calculated score ---
        finalScore: z.number().min(1).max(10).optional(),

        // --- Credits ---
        /**
         * References to actor records in src/content/actors/.
         * Populated by enrich-actors.ts — do not edit manually
         * while castDetailed is still present.
         */
        cast: z.array(reference("actors")).default([]),
        writers: z.array(z.string()).optional(),
        directors: z.array(z.string()).optional(),
        productionCompanies: z.array(z.string()).optional(),
        channel: optionalString,

        // --- TMDB fields (populated by enrich-tmdb.ts) ---
        tmdbId: z.number().optional(),
        tmdbType: z.enum(["movie", "tv"]).optional(),
        tmdbSlug: optionalString,
        year: z.string().regex(/^\d{4}$/).optional(),
        poster: z.string().startsWith("/images/").optional(),
        overview: z.string().max(500).optional(),

        /**
         * Temporary staging field written by enrich-tmdb.ts,
         * consumed and removed by enrich-actors.ts.
         * Should not be present in fully-enriched review files.
         */
        castDetailed: z
          .array(
            z.object({
              id: positiveInt,
              name: nonEmptyString,
              character: z.string().max(100),
            })
          )
          .optional(),
      })
      .refine((d) => d.category !== "movie" || d.tmdbType === "movie", {
        message: "Movies must use tmdbType 'movie'",
        path: ["tmdbType"],
      })
      .refine((d) => d.category !== "tv" || d.tmdbType === "tv", {
        message: "TV must use tmdbType 'tv'",
        path: ["tmdbType"],
      }),
});