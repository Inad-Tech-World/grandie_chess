/// <reference types="vitest/config" />
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import process from "node:process";
import { fileURLToPath } from "node:url";

const host = process.env.TAURI_DEV_HOST;

// https://vite.dev/config/
export default defineConfig(({ mode }) => ({
  plugins: [react()],

  // Development only: backend commands that can be slowed down on purpose
  // to check loading states (src/dev/slowCore.ts).
  resolve: {
    alias:
      mode === "development"
        ? [{ find: /^@tauri-apps\/api\/core$/, replacement: fileURLToPath(new URL("./src/dev/slowCore.ts", import.meta.url)) }]
        : [],
  },

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // 2. tauri expects a fixed port, fail if that port is not available
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
    watch: {
      // 3. tell Vite to ignore watching `src-tauri`
      ignored: ["**/src-tauri/**"],
    },
  },
  // Scan every source file up front so dependency optimisation never
  // reloads the page mid-session (it breaks fresh e2e runs).
  optimizeDeps: {
    entries: ["index.html", "src/**/*.{ts,tsx}"],
  },
  test: {
    environment: "jsdom",
    include: ["src/**/*.test.{ts,tsx}"],
    setupFiles: ["src/test/setup.ts"],
    css: false,
  },
}));
