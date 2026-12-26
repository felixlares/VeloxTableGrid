import { defineConfig } from 'vite';

export default defineConfig({
  worker: {
    format: 'es',
  },
  build: {
    outDir: 'dist-lib',
    lib: {
      entry: 'src/index.ts',
      name: 'VeloxTableGrid',
      fileName: (format) => `veloxtablegrid.${format}.js`,
      formats: ['es', 'umd'],
    },
  },
});
