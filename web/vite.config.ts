import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";

// In development the page and the Data API share one origin through this proxy, so the browser needs no CORS rule.
// In production the same is done by whatever serves the page (the Data server, or a Cloudflare route to it).
export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: { alias: { "@": fileURLToPath(new URL("./src", import.meta.url)) } },
  server: {
    proxy: {
      "/api": process.env.DATA_URL ?? "http://127.0.0.1:8020",
      // MLflow's own screens, framed in the console: the Data server is the door (it answers only to the person's cookie).
      // `xfwd` tells it which site the browser used: the door only answers on the workspace's own site.
      "/superset-ui": { target: process.env.DATA_URL ?? "http://127.0.0.1:8020", xfwd: true },
      "/airflow-ui": { target: process.env.DATA_URL ?? "http://127.0.0.1:8020", xfwd: true },
      "/mlflow-ui": { target: process.env.DATA_URL ?? "http://127.0.0.1:8020", xfwd: true },
      // The optional ask box on Home: with VITE_AGENTS_URL=/agents the browser reaches an agents server on this origin too.
      // The Workspace editor: the page's own address, through Caddy, which asks the Data server who may come in (deploy/dev/Caddyfile).
      "/ide": { target: process.env.IDE_PROXY_URL ?? "http://127.0.0.1:8099", ws: true },
      "/agents": { target: process.env.AGENTS_URL ?? "http://127.0.0.1:8000", rewrite: (p: string) => p.replace(/^\/agents/, "") },
    },
  },
  test: { environment: "node", exclude: ["e2e/**", "node_modules/**"] },
});
