import { defineConfig } from "@playwright/test";
export default defineConfig({
  testDir: "tests",
  workers: 1,
  timeout: 60000,
  use: {
    channel: process.env.CODR_BROWSER || "chrome",
    viewport: { width: 1380, height: 840 },
    screenshot: "only-on-failure",
    actionTimeout: 5000,
  },
});
