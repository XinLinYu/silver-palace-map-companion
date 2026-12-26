import { defineConfig } from 'vite';

export default defineConfig(({ mode }) => ({
  base: mode === 'phone' ? '/phone/' : '/',
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: '127.0.0.1',
  },
  build: {
    target: 'es2022',
    outDir: mode === 'phone' ? 'dist/phone' : 'dist',
    emptyOutDir: true,
    rollupOptions: {
      input: mode === 'phone' ? 'mobile.html' : 'index.html',
      output: {
        manualChunks(id) {
          if (id.includes('node_modules/leaflet')) {
            return 'vendor-leaflet';
          }
          if (id.includes('src/data/elevationMeta.json')) {
            return 'elevation-meta';
          }
          return undefined;
        },
      },
    },
  },
}));
