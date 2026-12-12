/**
 * schemaHelpers.ts
 * 
 * Reusable Zod helpers for content schemas
 */

import { z, reference } from "./collectionImports";

export const nonEmptyString = z.string().min(1);
export const optionalString = z.string().optional();
export const positiveInt = z.number().int().positive();

/**
 * themesField.ts
 *
 * Creates an optional themes reference array field.
 *
 * Options:
 * - required: if true, field must be present
 */

interface ThemesOptions {
  required?: boolean;
}

export const themesField = (opts?: ThemesOptions) => {
  const schema = z.array(reference("themes"));

  return opts?.required ? schema : schema.optional();
};