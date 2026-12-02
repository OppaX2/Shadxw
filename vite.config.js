import { defineConfig } from 'vite';

export default defineConfig({
  clearScreen: false,
  server: {
    host: '127.0.0.1',
    port: 5173,
    strictPort: true,
    watch: {
      // Rust/Cargo writes and locks executable build artifacts here while Tauri compiles.
      // Vite must not watch this generated directory on Windows.
      ignored: ['**/src-tauri/target/**', '**/target/**']
    }
  },
  build: {
    target: 'es2022',
    sourcemap: false,
    minify: 'esbuild'
  }
});
