// @ts-check

/**
 * Astro configuration
 */

import { defineConfig } from 'astro/config';

import alpinejs from '@astrojs/alpinejs';
import mdx from '@astrojs/mdx';
import netlify from '@astrojs/netlify';
import sitemap from '@astrojs/sitemap';

import path from 'node:path';

import { remarkScreenplay } from './src/plugins/remark-screenplay.ts';

const root = path.resolve('./src');

export default defineConfig({
  /**
   * Production site URL
   */
  site: 'https://writty.netlify.app',

  /**
   * Astro integrations
   */
  integrations: [
    alpinejs(),

    mdx({
      remarkPlugins: [remarkScreenplay],
    }),

    sitemap(),
  ],

  /**
   * Netlify adapter: only for building the site.
   * In `astro dev` it would also start a copy of Netlify's edge servers, which wReady
   * doesn't use and which fails with current Deno versions, putting an error over the page.
   */
  adapter: process.argv.includes('dev') ? undefined : netlify(),

  /**
   * Vite configuration
   */
  vite: {
    // The desktop app's build folder has thousands of files that change
    server: { watch: { ignored: ['**/script-editor/**'] } },
    resolve: {
      alias: {
        '@': root,
      },
    },
  },
});