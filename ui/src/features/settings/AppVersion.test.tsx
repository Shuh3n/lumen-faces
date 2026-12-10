import { render, screen } from "@testing-library/react";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

import { AppVersion } from "./AppVersion";

// Vitest runs from `ui/`.
const repoFile = (path: string) => readFileSync(resolve(process.cwd(), "..", path), "utf-8");

describe("AppVersion", () => {
  it("shows the version of the app", () => {
    render(<AppVersion />);
    expect(screen.getByText(`Version ${__APP_VERSION__}`)).toBeInTheDocument();
  });

  it("matches the version the installer is built with", () => {
    expect(__APP_VERSION__).toBe((JSON.parse(repoFile("src-tauri/tauri.conf.json")) as { version: string }).version);
    const cargo = repoFile("Cargo.toml");
    expect(cargo).toContain(`[workspace.package]\r\nversion = "${__APP_VERSION__}"`.replace(/\r\n/g, cargo.includes("\r\n") ? "\r\n" : "\n"));
  });
});
