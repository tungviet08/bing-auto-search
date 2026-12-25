import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import path from 'node:path';

export default defineConfig({
  plugins: [react()],
  resolve: {
    alias: {
      '@': path.resolve(__dirname, 'src'),
    },
  },
  define: {
    'process.env.NODE_ENV': JSON.stringify('production'),
  },
  build: {
    outDir: path.resolve(__dirname, '../ui/arc'),
    emptyOutDir: true,
    lib: {
      entry: path.resolve(__dirname, 'src/main.tsx'),
      name: 'ArcChartWidget',
      formats: ['iife'],
      fileName: () => 'arc-chart.js',
    },
    rollupOptions: {
      output: {
        assetFileNames: (info) =>
          info.name?.endsWith('.css') ? 'arc-chart.css' : 'assets/[name][extname]',
      },
    },
  },
});
