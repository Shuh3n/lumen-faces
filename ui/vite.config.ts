import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

// The dev server port must match `devUrl` in src-tauri/tauri.conf.json.
export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  // WebView2 is Chromium: no need to transpile further down.
  build: { target: "chrome105", sourcemap: false },
  test: { environment: "node", include: ["src/**/*.test.ts"] },
});
