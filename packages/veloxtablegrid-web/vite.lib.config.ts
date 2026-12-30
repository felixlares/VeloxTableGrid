import { readFileSync } from 'node:fs';
import { defineConfig } from 'vite';

const pkg = JSON.parse(readFileSync(new URL('./package.json', import.meta.url), 'utf8'));

export default defineConfig({
  define: {
    __VTG_VERSION__: JSON.stringify(pkg.version),
    __VTG_PACKAGE__: JSON.stringify(pkg.name),
  },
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
