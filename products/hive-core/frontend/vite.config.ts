import { fileURLToPath } from "node:url";
import { defineConfig, loadEnv } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import { tanstackRouter } from "@tanstack/router-plugin/vite";

const page = (path: string) => fileURLToPath(new URL(path, import.meta.url));

// Two pages: Tendwright's front page, and the rest of HiveCore under /control/ until it
// moves to the new look too.
//
// SPA, not TanStack Start. HiveCore is a single-operator console behind an API key:
// SSR buys nothing here, and a Node server would be a second place that holds the
// operator credential. Every fact comes from the Rust backend on VITE_API_URL.
export default defineConfig(({ mode }) => ({
  build: { rollupOptions: { input: { home: page("index.html"), control: page("control/index.html") } } },
  plugins: [
    tanstackRouter({ target: "react", autoCodeSplitting: true }),
    react(),
    tailwindcss(),
  ],
  resolve: { tsconfigPaths: true, dedupe: ["react", "react-dom"], preserveSymlinks: true },
  // Tendwright's pages use the server that sent them, so development needs a stand-in.
  server: {
    port: 5183,
    proxy: loadEnv(mode, ".", "VITE_").VITE_TENDWRIGHT ? { "/api": "http://127.0.0.1:8100" } : undefined,
  },
  preview: { port: 4311 },
}));
