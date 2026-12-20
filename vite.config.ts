import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// AERO runs inside a Tauri WebView on Windows. Keep the dev port fixed so the
// Tauri config can point at it, and let Vite fail loudly instead of silently
// moving to another port.
export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: "127.0.0.1",
    watch: {
      ignored: ["**/src-tauri/**", "**/Onboarding *", "**/aero_dashboard/**", "**/aero_floating_launcher/**"],
    },
  },
  build: {
    target: "chrome110",
    sourcemap: false,
  },
  test: {
    environment: "node",
    include: ["src/**/*.test.ts"],
  },
});
