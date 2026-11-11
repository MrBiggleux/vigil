import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// The native version's assistant window (vigil-assistant): only the AI panel,
// embedded in the binary and served from a custom protocol, hence relative paths.
export default defineConfig({
  plugins: [react()],
  base: "./",
  build: {
    target: "es2022",
    outDir: "dist-assistant",
    emptyOutDir: true,
    chunkSizeWarningLimit: 1000,
    rollupOptions: { input: "assistant.html" },
  },
});
