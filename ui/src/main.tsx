import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { isTauri } from "./api";
import { App } from "./App";
import "./i18n";
import "./styles.css";

// Dev only, and only outside the Tauri window: a fake backend so the UI can be explored in
// a normal browser. `import.meta.env.DEV` is a build-time constant, so this whole branch
// (and the `./mock` chunk) is removed from production builds.
if (import.meta.env.DEV && !isTauri()) {
  const { installMock } = await import("./mock");
  installMock();
}

const queryClient = new QueryClient({
  defaultOptions: { queries: { refetchOnWindowFocus: false } },
});

const root = document.getElementById("root");
if (!root) throw new Error("missing #root");
createRoot(root).render(
  <StrictMode>
    <QueryClientProvider client={queryClient}>
      <App />
    </QueryClientProvider>
  </StrictMode>,
);
