import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { readFileSync } from "node:fs";
import { defineConfig } from "vitest/config";

// The version shown in Settings comes from this package, the single source the release checks.
const { version } = JSON.parse(readFileSync(new URL("./package.json", import.meta.url), "utf-8")) as { version: string };

// The dev server port must match `devUrl` in src-tauri/tauri.conf.json.
export default defineConfig({
  plugins: [react(), tailwindcss()],
  define: { __APP_VERSION__: JSON.stringify(version) },
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  build: {
    // WebView2 is Chromium: no need to transpile further down.
    target: "chrome105",
    sourcemap: false,
    // The CSP allows `font-src 'self'` only: fonts must stay real files, never data: URIs.
    assetsInlineLimit: 0,
  },
  test: {
    environment: "jsdom",
    include: ["src/**/*.test.{ts,tsx}"],
    setupFiles: ["src/test/setup.ts"],
    // CI runners are slower than dev machines; the default 5 s flakes on full-screen renders.
    testTimeout: 20_000,
    css: false,
  },
});
