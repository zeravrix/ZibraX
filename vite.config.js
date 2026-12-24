import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { resolve } from 'node:path';

const sfwOnly = process.env.VITE_SFW_ONLY === '1';

export default defineConfig({
  plugins: [svelte()],
  resolve: sfwOnly
    ? {
        alias: {
          './ContentFilterCard.svelte': resolve(
            import.meta.dirname,
            'src/lib/views/settings/ContentFilterCard.empty.svelte'
          ),
        },
      }
    : undefined,
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
  },
});
